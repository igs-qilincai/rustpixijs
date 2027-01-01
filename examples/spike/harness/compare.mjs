// Compares whole frames with those of PixiJS: what an application changes, the scene graph and the renderer.
//
// scripts/fetch-reference.sh downloads PixiJS. ROUNDS is how often everything is measured, OPT_LEVELS a list of levels
// for the WASM builds, such as mixed,z. BUILDS adds directories of target/spike/web that exist already. CASES is a
// regular expression for names, BACKENDS a list. Other programs can disturb, see quiet.mjs.
import { buildWeb } from './build.mjs';
import { withChrome } from './chrome.mjs';
import { withQuiet } from './quiet.mjs';
import { withServer } from './server.mjs';

const MANY = { sprites: 100_000, change: 'nothing' };
const CHANGING = { sprites: 10_000, change: 'textures' };
const SOURCES = { ...CHANGING, textures: 16 };
const ATLAS = { ...CHANGING, textures: 64, atlas: true };
const CASES = {
    'static, 64 textures': { ...MANY, textures: 64 },
    'static, blend modes in turn': { ...MANY, sprites: 10_000, textures: 1, blendRun: 1 },
    'static, 2 textures per batch': { ...MANY, sprites: 10_000, textures: 2, blendRun: 2 },
    'static, 1000 render groups': { ...MANY, textures: 1, groups: 1000 },
    'all move, 64 textures': { ...MANY, textures: 64, change: 'positions' },
    'other source': SOURCES,
    'other source, each its own': { ...SOURCES, spread: true },
    'other part of an atlas': ATLAS,
    'other part of an atlas, each its own': { ...ATLAS, spread: true },
    'other source, same size': { ...SOURCES, sized: true },
    'other source, same size, each its own': { ...SOURCES, sized: true, spread: true },
};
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
