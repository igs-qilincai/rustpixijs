// Compares the speed of rpixi and PixiJS. See the README, or run it without arguments.

import { existsSync } from 'node:fs';
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { parseArgs } from 'node:util';

import { LAST_STEP } from '../tests/demos/driver/capture.mjs';
import { recordCopies } from '../tests/demos/driver/copies.mjs';
import { COPIES, MANIFEST, readManifest } from '../tests/demos/driver/inventory.mjs';
import { DEMOS, buildAll, nativeProgram, readBuild, webDirectory } from './driver/build.mjs';
import {
    calibrate,
    calibrateTwice,
    calibrationFingerprint,
    isOutdated,
    problemOf,
    withHistory,
    withOthers,
} from './driver/calibrate.mjs';
import { SPINE_ENABLED, casesOf, readScenes, writtenScenes } from './driver/cases.mjs';
import { Watcher, problemsOf, startProblemsOf, stayAwake } from './driver/conditions.mjs';
import { renderDemos } from './driver/demo-report.mjs';
import { DemoBench, DemoSession, FULL_DEMOS, SMOKE_DEMOS, demoFingerprint } from './driver/demos.mjs';
import { readEnvironment } from './driver/environment.mjs';
import { GROUPS, isNative } from './driver/groups.mjs';
import { Bench } from './driver/measure.mjs';
import { OUTPUT, PIXI } from './driver/paths.mjs';
import { Recorder } from './driver/recorder.mjs';
import { exportData, formatSummary, renderReport } from './driver/report.mjs';
import { serve } from './driver/server.mjs';
import { FULL, METRICS, SMOKE, Session, currentFingerprints, requireDefaultBuild } from './driver/session.mjs';
import { expectedOf } from './driver/stats.mjs';
import { Store, assertPublic } from './driver/store.mjs';

const USAGE = `usage: node benchmarks/run.mjs <command> [options]

  list               the scenes, and which of them are written
  build              build rpixi for browsers and the desktop
  calibrate          check that known differences are found, and as large as they are
  scenes             measure scenes
  start              measure the time until the first frame, and the size of downloads (default build only)
  check-demos        only run the demos of rpixi, each with as many copies as will be measured
  copies             find out how many copies of each demo have to be measured, which only PixiJS decides
  parts              compare the time per frame of demos in parts with that of all steps in a row
  demos              measure the demos of the website
  report             write the data and the reports of what was measured so far
  all                build, calibrate, measure scenes and demos, and report

  --scene <names>    only these, such as sprites or sprites/moving/1000,tree
  --demo <ids>       only these
  --demo-group <g>   only those of these groups in tests/demos.toml, such as objects
  --group <names>    only these of ${Object.keys(GROUPS).join(', ')}
  --metric <names>   scenes: only these of ${METRICS.join(', ')}
  --copies <n>       demos, parts: instead of the number in tests/demos.toml. Only for trying things out
  --until <step>     demos, parts: the last step that is measured, 600 or more. Only for trying things out
  --skip <n>         demos, parts: so many steps at the beginning of each part do not count. Only for trying things out
  --write            copies: write the result to tests/demos.toml
  --name <name>      where to keep the data, below target/benchmarks. What is there is not measured again
  --smoke            only try out whether everything works
  --headless         without a window. Only for trying things out
  --no-build         all: take what was built before
`;

const { values: flags, positionals } = parseArgs({
    allowPositionals: true,
    options: {
        scene: { type: 'string' },
        demo: { type: 'string' },
        'demo-group': { type: 'string' },
        group: { type: 'string' },
        metric: { type: 'string' },
        copies: { type: 'string' },
        until: { type: 'string' },
        skip: { type: 'string' },
        write: { type: 'boolean', default: false },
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
// Keep the default runs, calibration and reports intact even when both commands use the same name.
const directory = join(OUTPUT, 'runs', name, SPINE_ENABLED ? 'with-spine' : '');
const groups = choose(flags.group, Object.keys(GROUPS));
/** Which steps of the demos are measured, if it is not as in a formal run. */
const ownSteps = {
    ...(flags.until && { until: numberOf('until', LAST_STEP) }),
    ...(flags.skip && { skip: numberOf('skip', 0) }),
};
/** Nothing that is only tried out has to be calibrated, and the report says so. */
const isFormal = !flags.smoke && !flags.headless && Object.keys(ownSteps).length === 0;

function numberOf(name, least) {
    const number = Number(flags[name]);
    if (!Number.isInteger(number) || number < least) throw new Error(`--${name} has to be a whole number, at least ${least}`);
    return number;
}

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

let hasStarted = false;

/**
 * Finds out whether the machine is quiet enough at all, and lists the largest programs if it is not. Only at the
 * start: a run that takes all night waits for what comes later, and does not stop.
 */
async function checkStart() {
    if (hasStarted || flags.smoke) return;
    hasStarted = true;
    const watcher = new Watcher();
    try {
        console.log('Looking at what other programs do for 10 seconds');
        const use = await watcher.usual();
        const problems = [...problemsOf(await watcher.conditions(), flags), ...(use ? startProblemsOf(use) : [])];
        if (problems.length === 0) return;
        const text = `The machine is not ready for a formal run:\n${problems.map((problem) => `  ${problem}`).join('\n')}`;
        if (isFormal) throw new Error(`${text}\nSee the list in benchmarks/README.md`);
        console.log(`${text}\nThis one only tries things out, so it goes on`);
    } finally {
        watcher.close();
    }
}

/** Runs `use` with everything that measuring needs, and lists what it could not measure. */
async function measure(use) {
    await readBuild();
    await checkStart();
    const server = await serve(webDirectory(false));
    const bench = new Bench({ server, native: await nativeProgram(), headless: flags.headless });
    const watcher = new Watcher({ isOff: flags.smoke });
    const awake = stayAwake();
    try {
        const { version } = JSON.parse(await readFile(join(PIXI, '../package.json'), 'utf8'));
        const versions = { headless: flags.headless, chrome: await bench.version(), pixi: version };
        await bench.close();
        await saveJson('environment.json', await readEnvironment());
        let calibration = await readJson('calibration.json');
        const build = { fingerprint: await calibrationFingerprint(), chrome: versions.chrome };
        const problemNow = (metric, group) => problemOf(calibration, build, metric, group);
        const shared = {
            watcher,
            isStrict: !flags.smoke,
            problemOf: isFormal ? problemNow : undefined,
        };
        const failures = [];
        const calibrateNow = async (chosen = groups) => {
            const options = { ...(flags.smoke ? SMOKE : FULL), ...versions };
            const recorder = new Recorder({ store: openStore('runs.jsonl'), options, ...shared });
            const found = { ...(await calibrate({ recorder, bench, groups: chosen, options })), isTrial: !isFormal };
            await bench.close();
            const describe = (check) => `${check.name}: ${check.value.toFixed(2)} instead of ${expectedOf(check)}`;
            const wrong = found.checks.filter((check) => !check.isRight);
            const problems = [...recorder.failures, ...wrong.map((check) => ({ ...check, id: 'calibration', problem: describe(check) }))];
            calibration = withOthers(withHistory(found, calibration, chosen, problems), calibration);
            await saveJson('calibration.json', calibration);
            return problems;
        };
        const renew = async () => {
            if (!isFormal || !calibration || !isOutdated(calibration)) return;
            console.log('The calibration is too old, so it is repeated');
            failures.push(...(await calibrateTwice(groups, calibrateNow)));
        };
        const isCalibrated = () =>
            groups.every((group) => !problemNow('time', group) && (isNative(group) || !problemNow('processes', group)));
        failures.push(...((await use({ bench, versions, shared, calibrateNow, isCalibrated, renew })) ?? []));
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

const measureDemos = (use, file = 'demos.jsonl') =>
    measure(async ({ versions, shared, renew }) => {
        const [manifest, ported] = [await readManifest(), await readPorted()];
        const options = { ...(flags.smoke ? SMOKE_DEMOS : FULL_DEMOS), ...ownSteps, ...versions };
        const bench = await DemoBench.open({ manifest, headless: flags.headless });
        try {
            const session = new DemoSession({ bench, store: openStore(file), options, manifest, ported, renew, ...shared });
            await use(session, chooseDemos(manifest));
            return session.failures;
        } finally {
            await bench.close();
        }
    });

function copiesOf({ copies }) {
    if (copies && !COPIES.includes(Number(copies))) throw new Error(`there can be ${COPIES.join(', ')} copies`);
    return copies && Number(copies);
}

/** The ids of the demos that the build contains. */
const readPorted = async () => JSON.parse(await readFile(join(DEMOS, 'ported.json'), 'utf8'));

function chooseDemos({ demo }) {
    const own = choose(flags['demo-group'], [...new Set(demo.map(({ group }) => group))]);
    const ids = choose(flags.demo, demo.map(({ id }) => id));
    return demo.filter(({ id, group }) => ids.includes(id) && own.includes(group));
}

const commands = {
    list() {
        const scenes = readScenes();
        for (const { id, isBracket } of casesOf(scenes, writtenScenes(scenes))) {
            console.log(`${id}${isBracket ? ' if needed for 60 frames per second' : ''}`);
        }
        for (const { name, missing } of scenes) if (missing) console.log(`${name}: not written yet, ${missing}`);
    },
    build: () => buildAll(),
    calibrate: () => measure(({ calibrateNow }) => calibrateNow()),
    scenes: (metrics = choose(flags.metric, METRICS)) =>
        measureScenes((session) => session.scenes(casesOf(readScenes(), flags.scene?.split(',')), groups, metrics)),
    start() {
        requireDefaultBuild();
        return measureScenes(async (session) => {
            await session.size();
            await session.start(groups);
        });
    },
    'check-demos': () => measureDemos((session, demos) => session.check(demos, groups)),
    copies: () =>
        measureDemos(async (session, demos) => {
            const found = await session.copies(demos);
            console.log(`The result is ${await saveJson('copies.json', found)}`);
            if (!flags.write) return;
            if (!isFormal) throw new Error('what was only tried out is not written to tests/demos.toml');
            let text = await readFile(MANIFEST, 'utf8');
            for (const [id, { copies, light, failed }] of Object.entries(found)) {
                text = recordCopies(text, id, { copies: copies ?? undefined, light, failed });
            }
            await writeFile(MANIFEST, text);
        }),
    parts: () =>
        measureDemos(async (session, demos) => {
            const found = await session.compareParts(demos, groups, { copies: copiesOf(flags) });
            for (const { id, group, parts, row, more, isApart } of found) {
                const times = `${formatSummary(parts)} ms in parts, ${formatSummary(row)} in a row`;
                console.log(`${id} ${group}: ${times}, ${(100 * more).toFixed(1)} % more${isApart ? ', which is too much' : ''}`);
            }
            console.log(`The result is ${await saveJson('parts.json', found)}`);
        }, 'parts.jsonl'),
    demos: () =>
        measureDemos((session, demos) => {
            const copies = copiesOf(flags);
            if (copies && isFormal) throw new Error('the number of copies is that of tests/demos.toml, unless it is only tried out');
            return session.demos(demos, groups, { copies });
        }),
    async report() {
        const last = await readJson('environment.json');
        if (!last) throw new Error(`nothing was measured as ${name}`);
        // The results are chosen by the files that are there now, whatever was measured last.
        const environment = { ...last, build: await readBuild() };
        const found = await readJson('calibration.json');
        // Otherwise it says nothing about these results.
        const calibration = found?.fingerprint === (await calibrationFingerprint()) ? found : undefined;
        const scenes = readScenes();
        const data = exportData({
            runs: openStore('runs.jsonl').runs,
            environment,
            calibration,
            fingerprints: await currentFingerprints(scenes),
        });
        if (data.options) {
            await saveJson('data.json', data);
            console.log(`The report is ${await save('REPORT.md', renderReport(data, scenes))}`);
        }
        const manifest = await readManifest();
        const { runs } = openStore('demos.jsonl');
        // All of them, whatever was chosen for measuring, or nobody would know that there are more.
        const demos = manifest.demo;
        const measured = new Set(runs.map(({ id }) => id.split('/')[0]));
        const fingerprints = new Map();
        for (const demo of demos.filter(({ id }) => measured.has(id))) {
            const fingerprint = await demoFingerprint(manifest, demo);
            for (const end of ['', ...COPIES.map((copies) => `/${copies}`)]) fingerprints.set(demo.id + end, fingerprint);
        }
        const demoData = exportData({ runs, environment, calibration, fingerprints });
        if (demoData.options) {
            await saveJson('demos.json', demoData);
            console.log(`The report about the demos is ${await save('DEMOS.md', renderDemos(demoData, demos, await readPorted()))}`);
        }
        if (!data.options && !demoData.options) throw new Error('nothing was measured with the present build');
    },
    async all() {
        await checkStart();
        if (!flags['no-build']) await commands.build();
        // Goes on without it if that was done a moment ago. What is wrong is not measured.
        await measure(({ calibrateNow, isCalibrated }) => (isCalibrated() ? [] : calibrateTwice(groups, calibrateNow)));
        const chosen = choose(flags.metric, METRICS);
        const isLong = (metric) => ['time', 'gpu', 'memory'].includes(metric);
        const steps = [
            () => commands.scenes(chosen.filter((metric) => !isLong(metric) || metric === 'time')),
            ...chosen.filter((metric) => isLong(metric) && metric !== 'time').map((metric) => () => commands.scenes([metric])),
            ...(SPINE_ENABLED ? [] : [commands.start]),
            commands.demos,
        ];
        for (const step of steps) {
            // Each of them can take so long that the calibration is too old for the next.
            if (isOutdated(await readJson('calibration.json'))) await measure(({ renew }) => renew());
            await step();
        }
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
