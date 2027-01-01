// Compares the speed of rpixi and PixiJS. See the README, or run it without arguments.

import { existsSync } from 'node:fs';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { parseArgs } from 'node:util';

import { buildNative, buildWeb, nativeProgram, webDirectory } from './driver/build.mjs';
import { calibrate } from './driver/calibrate.mjs';
import { casesOf, readScenes } from './driver/cases.mjs';
import { Watcher, stayAwake } from './driver/conditions.mjs';
import { readEnvironment } from './driver/environment.mjs';
import { GROUPS } from './driver/groups.mjs';
import { Bench } from './driver/measure.mjs';
import { OUTPUT, PIXI } from './driver/paths.mjs';
import { exportData, renderReport } from './driver/report.mjs';
import { serve } from './driver/server.mjs';
import { FULL, METRICS, SMOKE, Session } from './driver/session.mjs';
import { Store, assertPublic } from './driver/store.mjs';

const USAGE = `usage: node benchmarks/run.mjs <command> [options]

  list               the scenes, and which of them are written
  build              build rpixi for browsers and the desktop
  calibrate          check that known differences are found, and as large as they are
  scenes             measure scenes
  start              measure the time until the first frame, and the size of downloads
  report             write the data and the report of what was measured so far
  all                all of these

  --scene <names>    only these, such as sprites or sprites/moving/1000,tree
  --group <names>    only these of ${Object.keys(GROUPS).join(', ')}
  --metric <names>   only these of ${METRICS.join(', ')}
  --name <name>      where to keep the data, below target/benchmarks. What is there is not measured again
  --smoke            only try out whether everything works
  --headless         without a window. Only for trying things out
  --no-build         take what was built before
`;

const { values: flags, positionals } = parseArgs({
    allowPositionals: true,
    options: {
        scene: { type: 'string' },
        group: { type: 'string' },
        metric: { type: 'string' },
        name: { type: 'string' },
        smoke: { type: 'boolean', default: false },
        headless: { type: 'boolean', default: false },
        'no-build': { type: 'boolean', default: false },
    },
});

function choose(text, possible) {
    if (!text) return possible;
    const chosen = text.split(',');
    const unknown = chosen.find((name) => !possible.includes(name));
    if (unknown) throw new Error(`${unknown} is none of ${possible.join(', ')}`);
    return possible.filter((name) => chosen.includes(name));
}

const name = flags.name ?? (flags.smoke ? 'smoke' : 'full');
const directory = join(OUTPUT, 'runs', name);
const groups = choose(flags.group, Object.keys(GROUPS));
const openStore = () => new Store(join(directory, 'runs.jsonl'));

async function build() {
    if (groups.some((group) => GROUPS[group].engine === 'rpixi' && group !== 'R-N')) {
        console.log('Building for browsers');
        await buildWeb({ directory: webDirectory(false) });
    }
    if (groups.includes('R-N')) {
        console.log('Building for the desktop');
        await buildNative();
    }
}

/** Runs `use(session)` with everything that measuring needs. */
async function measure(use) {
    const store = openStore();
    const server = await serve(webDirectory(false));
    const bench = new Bench({ server, native: await nativeProgram(), headless: flags.headless });
    const watcher = new Watcher({ isOff: flags.smoke });
    const awake = stayAwake();
    try {
        const { version } = JSON.parse(await readFile(join(PIXI, '../package.json'), 'utf8'));
        const preset = flags.smoke ? SMOKE : FULL;
        const options = { ...preset, headless: flags.headless, chrome: await bench.version(), pixi: version };
        await saveJson('environment.json', await readEnvironment());
        const session = new Session({ bench, store, watcher, options, isStrict: !flags.smoke });
        await use(session, { bench, options });
        if (session.failures.length > 0) {
            console.log(`\n${session.failures.length} measurements are missing:`);
            for (const { id, group, metric, problem } of session.failures) {
                console.log(`  ${id} ${group} ${metric}: ${problem.split('\n')[0]}`);
            }
            process.exitCode = 1;
        }
    } finally {
        awake.close();
        watcher.close();
        await bench.close();
        await server.close();
    }
}

async function saveJson(name, data) {
    await save(name, `${JSON.stringify(data)}\n`);
}

async function save(name, text) {
    assertPublic(text);
    const path = join(directory, name);
    await mkdir(dirname(path), { recursive: true });
    await writeFile(path, text);
    return path;
}

const commands = {
    list() {
        const scenes = readScenes();
        for (const { id, isBracket } of casesOf(scenes, scenes.map(({ name }) => name))) {
            console.log(`${id}${isBracket ? ' if needed for 60 frames per second' : ''}`);
        }
        for (const { name, missing } of scenes) if (missing) console.log(`${name}: not written yet, ${missing}`);
    },
    build,
    scenes: () =>
        measure((session) =>
            session.scenes(casesOf(readScenes(), flags.scene?.split(',')), groups, choose(flags.metric, METRICS)),
        ),
    start: () =>
        measure(async (session) => {
            await session.size();
            await session.start(groups);
        }),
    calibrate: () =>
        measure(async (_, { bench, options }) => {
            await bench.close();
            const checks = await calibrate({ bench, groups, options });
            await saveJson('calibration.json', { options, checks });
            if (!checks.every((check) => check.isRight)) throw new Error('What is measured cannot be trusted');
        }),
    async report() {
        const path = join(directory, 'environment.json');
        if (!existsSync(path)) throw new Error(`nothing was measured as ${name}`);
        const data = exportData(openStore().runs, JSON.parse(await readFile(path, 'utf8')));
        await saveJson('data.json', data);
        console.log(`The report is ${await save('REPORT.md', renderReport(data, readScenes()))}`);
    },
    async all() {
        if (!flags['no-build']) await build();
        await commands.scenes();
        await commands.start();
        await commands.report();
    },
};

const command = commands[positionals[0]];
if (!command || positionals.length !== 1) {
    console.log(USAGE);
    process.exitCode = 2;
} else {
    try {
        await command();
    } catch (error) {
        console.error(error.message);
        process.exitCode = 1;
    }
}
