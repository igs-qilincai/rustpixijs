// Compares the speed of rpixi and PixiJS. See the README, or run it without arguments.

import { existsSync } from 'node:fs';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { parseArgs } from 'node:util';

import { buildAll, nativeProgram, readBuild, webDirectory } from './driver/build.mjs';
import { calibrate, calibrationFingerprint, problemOf } from './driver/calibrate.mjs';
import { casesOf, readScenes, writtenScenes } from './driver/cases.mjs';
import { Watcher, stayAwake } from './driver/conditions.mjs';
import { readEnvironment } from './driver/environment.mjs';
import { GROUPS } from './driver/groups.mjs';
import { Bench } from './driver/measure.mjs';
import { OUTPUT, PIXI } from './driver/paths.mjs';
import { Recorder } from './driver/recorder.mjs';
import { exportData, renderReport } from './driver/report.mjs';
import { serve } from './driver/server.mjs';
import { FULL, METRICS, SMOKE, Session, currentFingerprints } from './driver/session.mjs';
import { Store, assertPublic } from './driver/store.mjs';

const USAGE = `usage: node benchmarks/run.mjs <command> [options]

  list               the scenes, and which of them are written
  build              build rpixi for browsers and the desktop
  calibrate          check that known differences are found, and as large as they are
  scenes             measure scenes
  start              measure the time until the first frame, and the size of downloads
  report             write the data and the report of what was measured so far
  all                build, calibrate, measure, and report

  --scene <names>    only these, such as sprites or sprites/moving/1000,tree
  --group <names>    only these of ${Object.keys(GROUPS).join(', ')}
  --metric <names>   scenes: only these of ${METRICS.join(', ')}
  --name <name>      where to keep the data, below target/benchmarks. What is there is not measured again
  --smoke            only try out whether everything works
  --headless         without a window. Only for trying things out
  --no-build         all: take what was built before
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
/** Nothing that is only tried out has to be calibrated, and the report says so. */
const isFormal = !flags.smoke && !flags.headless;

const openStore = (file) => new Store(join(directory, file));

async function readJson(file) {
    const path = join(directory, file);
    return existsSync(path) ? JSON.parse(await readFile(path, 'utf8')) : undefined;
}

async function save(file, text) {
    assertPublic(text);
    const path = join(directory, file);
    await mkdir(dirname(path), { recursive: true });
    await writeFile(path, text);
    return path;
}

const saveJson = (file, data) => save(file, `${JSON.stringify(data)}\n`);

/** Runs `use` with everything that measuring needs, and lists what it could not measure. */
async function measure(use) {
    await readBuild();
    const server = await serve(webDirectory(false));
    const bench = new Bench({ server, native: await nativeProgram(), headless: flags.headless });
    const watcher = new Watcher({ isOff: flags.smoke });
    const awake = stayAwake();
    try {
        const { version } = JSON.parse(await readFile(join(PIXI, '../package.json'), 'utf8'));
        const versions = { headless: flags.headless, chrome: await bench.version(), pixi: version };
        await bench.close();
        await saveJson('environment.json', await readEnvironment());
        const [calibration, fingerprint] = [await readJson('calibration.json'), await calibrationFingerprint()];
        const shared = {
            watcher,
            isStrict: !flags.smoke,
            problemOf: isFormal ? (metric, group) => problemOf(calibration, fingerprint, metric, group) : undefined,
        };
        const failures = (await use({ bench, versions, shared })) ?? [];
        if (failures.length === 0) return;
        console.log(`\n${failures.length} measurements are missing:`);
        for (const { id, group, metric, problem } of failures) {
            console.log(`  ${id} ${group} ${metric}: ${problem.split('\n')[0]}`);
        }
        process.exitCode = 1;
    } finally {
        awake.close();
        watcher.close();
        await bench.close();
        await server.close();
    }
}

const measureScenes = (use) =>
    measure(async ({ bench, versions, shared }) => {
        const options = { ...(flags.smoke ? SMOKE : FULL), ...versions };
        const session = new Session({ bench, store: openStore('runs.jsonl'), options, ...shared });
        await use(session);
        return session.failures;
    });

const commands = {
    list() {
        const scenes = readScenes();
        for (const { id, isBracket } of casesOf(scenes, writtenScenes(scenes))) {
            console.log(`${id}${isBracket ? ' if needed for 60 frames per second' : ''}`);
        }
        for (const { name, missing } of scenes) if (missing) console.log(`${name}: not written yet, ${missing}`);
    },
    build: () => buildAll(),
    calibrate: () =>
        measure(async ({ bench, versions, shared }) => {
            const options = { ...(flags.smoke ? SMOKE : FULL), ...versions };
            const recorder = new Recorder({ store: openStore('runs.jsonl'), options, ...shared });
            const calibration = await calibrate({ recorder, bench, groups, options });
            await saveJson('calibration.json', calibration);
            return calibration.checks
                .filter((check) => !check.isRight)
                .map(({ name, group, metric, value, expected }) => ({
                    id: 'calibration',
                    group,
                    metric,
                    problem: `${name}: ${value.toFixed(2)} instead of ${expected}`,
                }));
        }),
    scenes: () =>
        measureScenes((session) =>
            session.scenes(casesOf(readScenes(), flags.scene?.split(',')), groups, choose(flags.metric, METRICS)),
        ),
    start: () =>
        measureScenes(async (session) => {
            await session.size();
            await session.start(groups);
        }),
    async report() {
        const environment = await readJson('environment.json');
        if (!environment) throw new Error(`nothing was measured as ${name}`);
        const last = await readJson('calibration.json');
        // Otherwise it says nothing about these results.
        const calibration = last?.fingerprint === (await calibrationFingerprint()) ? last : undefined;
        const scenes = readScenes();
        const data = exportData({
            runs: openStore('runs.jsonl').runs,
            environment,
            calibration,
            fingerprints: await currentFingerprints(scenes),
        });
        if (!data.options) throw new Error('nothing was measured with the present build');
        await saveJson('data.json', data);
        console.log(`The report is ${await save('REPORT.md', renderReport(data, scenes))}`);
    },
    async all() {
        if (!flags['no-build']) await commands.build();
        const [last, fingerprint] = [await readJson('calibration.json'), await calibrationFingerprint()];
        // Goes on without it if that was done a moment ago. What is wrong is not measured.
        const isCalibrated = groups.every((group) => !problemOf(last, fingerprint, 'time', group));
        if (!isCalibrated) await commands.calibrate();
        await commands.scenes();
        await commands.start();
        await commands.report();
    },
};

const command = Object.hasOwn(commands, positionals[0] ?? '') && commands[positionals[0]];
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
