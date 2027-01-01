// Compares whole frames with those of PixiJS: what an application changes, the scene graph and the renderer.
//
// scripts/fetch-reference.sh downloads PixiJS. ROUNDS is how often everything is measured, OPT_LEVELS a list of levels
// for the WASM builds, such as mixed,z. BUILDS adds directories of target/spike/web that exist already. CASES is a
// regular expression for names, BACKENDS a list. Other programs can disturb, see quiet.mjs.
import { buildWeb } from './build.mjs';
import { withChrome } from './chrome.mjs';
import * as filters from './page/scenes/filters.mjs';
import * as graphics from './page/scenes/graphics.mjs';
import * as masks from './page/scenes/masks.mjs';
import * as sprites from './page/scenes/sprites.mjs';
import { withQuiet } from './quiet.mjs';
import { withServer } from './server.mjs';

/** The files of page/scenes, by their names. */
const SCENES = { sprites, graphics, filters, masks };
const CASES = Object.fromEntries(
    Object.entries(SCENES).flatMap(([scene, { CASES }]) =>
        Object.entries(CASES).map(([name, options]) => [`${scene}: ${name}`, { scene, ...options }]),
    ),
);
// JavaScript is only fast after a while.
const COUNTS = { warmUp: 150, frames: 150 };
const COLUMNS = ['change', 'update', 'render', 'cpu', 'frame'];

const median = (list) => list.toSorted((a, b) => a - b)[Math.floor(list.length / 2)];

export async function compare() {
    const engines = process.env.BUILDS?.split(',') ?? [];
    for (const optLevel of (process.env.OPT_LEVELS ?? 'mixed,z').split(',').filter(Boolean)) {
        engines.push((await buildWeb('both', { optLevel })).id);
    }
    engines.push('pixi');
    const wanted = new RegExp(process.env.CASES ?? '');
    const names = Object.keys(CASES).filter((name) => wanted.test(name));
    const rounds = Number(process.env.ROUNDS ?? 3);
    const runs = [];
    // The rate of the display must not matter.
    const flags = ['--disable-frame-rate-limit', '--disable-gpu-vsync'];
    await withServer((port) =>
        withQuiet((quietly) =>
            withChrome({ flags }, async (browser) => {
                for (let round = 0; round < rounds; round++) {
                    for (const backend of process.env.BACKENDS?.split(',') ?? ['webgl', 'webgpu']) {
                        for (const name of names) {
                            // Each of them is first in turn.
                            for (const position of engines.keys()) {
                                const engine = engines[(position + round) % engines.length];
                                const result = await quietly(async () => {
                                    const page = await browser.open(`http://localhost:${port}/compare.html`);
                                    try {
                                        const job = { engine, backend, options: CASES[name], ...COUNTS };
                                        return await page.call((job) => compare(job), job);
                                    } finally {
                                        await page.close();
                                    }
                                });
                                runs.push({ round, backend, case: name, engine, ...result });
                                const times = COLUMNS.map((column) => `${column} ${result[column].toFixed(2)}`);
                                console.log(`${round + 1} ${backend}, ${name}, ${engine}: ${times.join(', ')}`);
                            }
                        }
                    }
                }
            }),
        ),
    );

    const summary = Object.values(Object.groupBy(runs, (run) => [run.backend, run.case, run.engine].join())).map(
        (same) => ({
            backend: same[0].backend,
            case: same[0].case,
            engine: same[0].engine,
            draws: same[0].draws,
            ...Object.fromEntries(COLUMNS.map((column) => [column, median(same.map((run) => run[column]))])),
        }),
    );
    const rows = summary.map((row) => {
        const is = (other) => other.engine === 'pixi' && other.backend === row.backend && other.case === row.case;
        const pixi = summary.find(is);
        return {
            ...row,
            ...Object.fromEntries(COLUMNS.map((column) => [column, +row[column].toFixed(3)])),
            'cpu / PixiJS': +(row.cpu / pixi.cpu).toFixed(2),
            'frame / PixiJS': +(row.frame / pixi.frame).toFixed(2),
        };
    });
    console.table(rows);
    return { data: { rows, runs }, failures: [] };
}
