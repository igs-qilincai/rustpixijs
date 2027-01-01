// Measures the demos of the website: as they are, and enlarged. tests/demos has their pages, and demos.toml says which
// there are. Only what is different from the scenes is here.

import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

import { LAST_STEP, capture, pageSize } from '../../tests/demos/driver/capture.mjs';
import { findCopies } from '../../tests/demos/driver/copies.mjs';
import { COPIES, sourceFiles } from '../../tests/demos/driver/inventory.mjs';
import { pageOf, rpixiPageOf } from '../../tests/demos/driver/pages.mjs';
import { BACKEND_OF, directoryOf, judge, pixiBuild, rpixiBuild, store } from '../../tests/demos/driver/results.mjs';
import { serve } from '../../tests/demos/driver/server.mjs';
import { run, runOrThrow } from '../../tests/visual/driver/tools.mjs';
import { DEMOS, DEMO_PICTURES, DRIVERS, filesBelow, fingerprint, nativeProgram, packageFiles } from './build.mjs';
import { bundle } from './bundle.mjs';
import { Chrome } from './chrome.mjs';
import { GROUPS, PAIRS, isNative } from './groups.mjs';
import { runNative } from './measure.mjs';
import { HERE, OUTPUT, REFERENCE, ROOT } from './paths.mjs';
import { Recorder, inTurn } from './recorder.mjs';
import { CLOCK_MS, medianOf, summarize, timeGap } from './stats.mjs';
import { withoutSecrets } from './store.mjs';

/**
 * What PLAN.md asks for. If a result is close, `more` repetitions follow, and only these count then. `until` is the last
 * step, unless the demo has an end of its own, and `skip` says how many steps at the beginning of each part do not count.
 * Trying things out decides about both before a formal run.
 */
export const FULL_DEMOS = { repetitions: 3, more: 5, until: LAST_STEP, skip: 0 };
/** Only shows that everything works. */
export const SMOKE_DEMOS = { ...FULL_DEMOS, repetitions: 1, more: 0, steps: 30 };

/** The parts take turns, because a demo does not do the same all the time. See `PACES` in page/measure.js. */
const IN_PARTS = ['together', 'alone', 'together', 'alone', 'together', 'alone'];
/**
 * With fewer steps, the parts would be so short that it matters how each of them begins and ends. So the demo runs twice,
 * and all steps are for one of both times.
 */
const ENOUGH_STEPS = 300;
/** If the time per frame in parts is different by more, PLAN.md lets the first steps of each part not count. */
const SAME_IN_PARTS = 0.03;

/** The names that demos.toml has for the groups. */
export const CELLS = { 'P-GPU': 'p_gpu', 'P-GL': 'p_gl', 'R-GPU': 'r_gpu', 'R-GL': 'r_gl', 'R-N': 'r_n' };
/** There are as many copies as it takes to need so long for a frame. */
export const ENOUGH_MS = 4;
/** PixiJS decides how many copies there are, and may not take longer. What rpixi takes is measured, however long it is. */
const TIMEOUT = { pixi: 3 * 60_000, rpixi: 30 * 60_000 };

export const DEMO_VALUES = {
    time: (result) => result.frameMs,
    cpu: (result) => medianOf(result.cpuUs) / 1000,
};

const isOurs = (group) => GROUPS[group].engine === 'rpixi';

/** The first and the last step that are measured. Those before are for warming up. */
export function stepsOf({ measure }, { steps, until = LAST_STEP } = {}) {
    const [first, last] = measure ?? [LAST_STEP / 2 + 1, until];
    return steps ? [Math.min(first, steps + 1), Math.min(last, 2 * steps)] : [first, last];
}

/** What has to run for the times of a demo, each in a Chrome of its own: `steps`, `paces` and `skip` of page/demo.js. */
export function timedJobsOf(demo, options = {}) {
    const steps = stepsOf(demo, options);
    const [first, last] = stepsOf(demo);
    if (last + 1 - first < ENOUGH_STEPS) return ['together', 'alone'].map((pace) => ({ steps, paces: [pace], skip: 0 }));
    const { skip = 0 } = options;
    const length = Math.floor((steps[1] + 1 - steps[0]) / IN_PARTS.length);
    if (skip >= length) throw new Error(`a part only has ${length} steps, so ${skip} cannot be left out`);
    return [{ steps, paces: IN_PARTS, skip }];
}

/** One result out of those of `timedJobsOf`, each of which has a part of it. What all of them have is from the first. */
export function joinResults(results) {
    const joined = Object.assign({}, ...results.toReversed());
    for (const name of ['display', 'messages']) {
        const list = results.flatMap((result) => result[name] ?? []);
        if (list.length > 0) joined[name] = list;
    }
    if (results.some(({ isVisible }) => isVisible === false)) joined.isVisible = false;
    // Both parts must confirm the scheduler was off. Older runs have no reading.
    if (results.some(({ scheduledGc }) => scheduledGc === true)) joined.scheduledGc = true;
    else if (results.some(({ scheduledGc }) => scheduledGc !== false)) delete joined.scheduledGc;
    return joined;
}

/** @param ported - ids of the demos that the build of rpixi contains */
export function canRun(demo, group, ported) {
    const state = demo[CELLS[group]];
    return isOurs(group) ? state !== 'n/a' && ported.includes(demo.id) : state === 'run';
}

/** Whether a comparison has to be decided by more repetitions. Both are lists of results. */
export function isClose(ours, theirs) {
    return Object.entries(DEMO_VALUES).some(([name, valueOf]) => {
        const [left, right] = [ours, theirs].map((results) => summarize(results.map(valueOf)));
        const gap = timeGap(left, right, name === 'cpu' ? CLOCK_MS : 0);
        // The clock cannot tell them apart, however often they are measured.
        if (gap.withinClock) return false;
        return gap.overlaps || (gap.atLeastFivePercent && gap.atMostFifteenPercent);
    });
}

/** Measures one job in one group. */
export class DemoBench {
    #manifest;
    #server;
    #native;
    #headless;
    #list;

    /**
     * @param web - directory with the web build of examples/demos
     * @param native - the path of the desktop program
     */
    static async open({ manifest, headless, web = DEMOS, native }) {
        const bench = new DemoBench();
        bench.#manifest = manifest;
        bench.#headless = headless;
        bench.#native = native ?? (await nativeProgram());
        bench.#list = join(OUTPUT, 'demos.json');
        await mkdir(OUTPUT, { recursive: true });
        await writeFile(bench.#list, JSON.stringify(manifest));
        bench.#server = await serve(manifest, { rpixi: web });
        return bench;
    }

    /** @param job.metric - see page/demo.js, also for `paces` and `skip` */
    run(group, { demo, copies, metric, steps: [first, last], paces = IN_PARTS, skip = 0 }) {
        const { engine, backend } = GROUPS[group];
        const addressOf = { pixi: pageOf, rpixi: rpixiPageOf }[engine];
        const address = addressOf({ demo, backend, copies, measure: true });
        const job = { metric, engine, backend, first, last, paces, skip, size: pageSize(demo, copies) };
        return isNative(group) ? this.#runNative(demo, address, job) : this.#runWeb(address, job, TIMEOUT[engine]);
    }

    async #runWeb(address, { size: [width, height], ...job }, timeout) {
        const chrome = await Chrome.launch({ headless: this.#headless });
        try {
            const page = await chrome.openPage();
            await page.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
            for (const source of [await ownScript(job), ...(await demoScripts())]) {
                await page.send('Page.addScriptToEvaluateOnNewDocument', { source });
            }
            await page.open(this.#server.url + address);
            const result = await page.evaluate('globalThis.measureDemo()', { timeout });
            if (page.messages.length > 0) result.messages = page.messages;
            return result;
        } finally {
            await chrome.close();
        }
    }

    async #runNative(demo, address, { metric, engine, backend, ...more }) {
        // The page would get the same.
        const query = new URL(address, 'http://localhost').searchParams;
        const [copies, input] = ['copies', 'input'].map((name) => JSON.parse(query.get(name)));
        const files = { list: this.#list, reference: REFERENCE };
        const job = { demo: demo.id, copies, input, isTimed: metric === 'time', ...more, ...files };
        const result = await runNative(this.#native, ['demo', JSON.stringify(job)], { timeout: TIMEOUT.rpixi });
        // In browsers, what a demo logs as an error is one as well.
        if (result.messages) throw new Error(result.messages.join('\n'));
        return result;
    }

    /** Compares pictures of the builds that are measured, by the rules of tests/demos. Those of PixiJS have to be there. */
    async compare(demo, groups) {
        const jobs = groups.map((group) => ({ demo, cell: CELLS[group], backend: BACKEND_OF[CELLS[group]] }));
        const web = jobs.filter(({ cell }) => cell !== 'r_n');
        const build = await rpixiBuild(DEMOS);
        const onResult = ({ cell }, result) => store(directoryOf(cell, demo), { ...result, build });
        if (web.length > 0) await capture(this.#manifest, web, { page: rpixiPageOf, rpixi: DEMOS, onResult });
        let desktop;
        if (web.length < jobs.length) {
            // Its errors are in the files that are compared.
            await run(DEMO_PICTURES, ['--demo', demo.id], { capture: true });
            desktop = (await runOrThrow(DEMO_PICTURES, ['--build'], { capture: true })).trim();
        }
        const builds = { pixi: await pixiBuild(this.#manifest, demo), rpixi: build, desktop };
        const found = {};
        for (const group of groups) {
            const { verdict, problems } = await judge(demo, CELLS[group], { builds });
            found[group] = verdict === 'passed' ? {} : { problem: problems[0] ?? verdict };
        }
        return found;
    }

    findCopies(demo, start) {
        return findCopies(this.#manifest, demo, start);
    }

    async close() {
        await this.#server.close();
    }
}

/** Comes before all others, so that it gets the real clocks. */
async function ownScript(job) {
    const start = `globalThis.measureDemo = ${await bundle('demo.js')}.watchDemo(${JSON.stringify(job)});`;
    // Not in the empty page that comes first.
    return `if (location.protocol === 'http:') ${start}`;
}

/** The same that tests/demos adds to every page. */
function demoScripts() {
    const names = ['witness.js', 'canvas2d.js'];
    return Promise.all(names.map((name) => readFile(join(ROOT, 'tests/demos/page', name), 'utf8')));
}

/** Where everything is that a fingerprint depends on. Tests have files of their own. */
const PLACES = {
    reference: REFERENCE,
    /** The main file of a demo and what it imports, below `reference`. */
    sourcesOf: async ({ source }) => [...(await sourceFiles(source)).files.keys()],
    /** For browsers, what is measured on the desktop, and what draws the pictures there. */
    builds: async () => [...filesBelow(DEMOS), await nativeProgram(), DEMO_PICTURES],
};

/** Everything that runs for a demo, or only what belongs to PixiJS. */
export async function filesOfDemo(demo, { onlyPixi = false } = {}, { reference, sourcesOf, builds } = PLACES) {
    const npm = join(reference, 'npm');
    return [
        join(npm, 'pixi.js/dist/pixi.min.mjs'),
        ...demo.packages.flatMap((name) => packageFiles(name, npm)),
        ...[...(await sourcesOf(demo)), ...demo.assets].map((file) => join(reference, file)),
        ...DRIVERS,
        join(HERE, 'driver/demos.mjs'),
        // The addresses with the input, the size of the page, and what the server makes of TypeScript.
        ...['pages', 'capture', 'server'].map((name) => join(ROOT, `tests/demos/driver/${name}.mjs`)),
        ...filesBelow(join(HERE, 'page')),
        ...filesBelow(join(ROOT, 'tests/demos/page')),
        ...(onlyPixi ? [] : await builds()),
    ];
}

/**
 * Changes with these files. The number of copies is part of the id of a run, so what demos.toml says about it does not
 * count.
 */
export async function demoFingerprint(manifest, demo, options, places) {
    const { copies, light, copies_failed: _, ...entry } = demo;
    const files = await filesOfDemo(demo, options, places);
    return fingerprint(files, JSON.stringify([entry, manifest.patch, manifest.font]));
}

export class DemoSession {
    #bench;
    #recorder;
    #store;
    #manifest;
    #ported;
    #problemOf;
    #renew;
    #options;
    #log;

    /**
     * @param manifest - the parsed demos.toml
     * @param ported - ids of the demos that the build of rpixi contains
     * @param options - `FULL_DEMOS` or something like it, with `headless` and versions. Part of what decides whether
     *     something is done already
     * @param isStrict - times only count if nothing disturbed them
     * @param problemOf - see `Session`
     * @param renew - calibrates again if that was too long ago, which changes what `problemOf` says
     */
    constructor({
        bench,
        store,
        watcher,
        options,
        isStrict,
        manifest,
        ported,
        problemOf = () => undefined,
        renew = async () => {},
        log = console.log,
    }) {
        this.#bench = bench;
        this.#store = store;
        this.#recorder = new Recorder({ store, watcher, options, isStrict, log });
        this.#options = options;
        this.#manifest = manifest;
        this.#ported = ported;
        this.#problemOf = problemOf;
        this.#renew = renew;
        this.#log = log;
    }

    /** What could not be measured at all. */
    get failures() {
        return this.#recorder.failures;
    }

    /** See `demoFingerprint`. */
    fingerprintOf(demo, options) {
        return demoFingerprint(this.#manifest, demo, options);
    }

    async #measure(demo, group, copies, metric, { repetition = 1, fingerprint }) {
        const run = { id: `${demo.id}/${copies}`, group, metric, repetition, fingerprint };
        const isTimed = metric === 'time';
        const jobs = isTimed ? timedJobsOf(demo, this.#options) : [{ steps: stepsOf(demo, this.#options) }];
        const start = async () => {
            const results = [];
            for (const job of jobs) results.push(await this.#bench.run(group, { demo, copies, metric, ...job }));
            return joinResults(results);
        };
        const done = await this.#recorder.measure(run, start, { isTimed });
        if (done && isTimed) this.#log(`  ${describe(done)}`);
        return done;
    }

    /**
     * Everything about one demo after the other, so that what is done is complete.
     *
     * @param options.copies - instead of the number in demos.toml. For trying things out
     */
    async demos(demos, groups, { copies } = {}) {
        // Groups that are not calibrated. They stay out, also if a later calibration is right, until somebody has a look.
        const leftOut = new Map();
        for (const [i, demo] of demos.entries()) {
            // All of them take longer than a calibration is valid.
            await this.#renew();
            for (const group of groups.filter((group) => !leftOut.has(group))) {
                const problem = this.#problemOf('time', group);
                if (!problem) continue;
                leftOut.set(group, problem);
                this.failures.push({ id: i === 0 ? 'everything' : `everything from ${demo.id} on`, group, metric: 'time', problem });
            }
            const fingerprint = await this.fingerprintOf(demo);
            const runnable = groups.filter((group) => canRun(demo, group, this.#ported));
            for (const group of runnable.filter((group) => leftOut.has(group))) {
                // For the report, which would not know why there is nothing.
                const run = { id: demo.id, group, metric: 'calibration', repetition: 1, fingerprint, options: this.#options };
                this.#store.add({ ...run, time: new Date().toISOString(), result: { problem: leftOut.get(group) } });
            }
            const possible = runnable.filter((group) => !leftOut.has(group));
            const refused = await this.#refused(demo, possible.filter(isOurs), fingerprint);
            const allowed = possible.filter((group) => !refused.includes(group));
            const enlarged = copies ?? demo.copies;
            if (!enlarged && possible.length > 0) this.#log(`  ${demo.id}: demos.toml has no number of copies yet, so it is not enlarged`);
            for (const count of new Set([1, enlarged ?? 1])) {
                await this.#measureCopies(demo, allowed, count, { isEnlarged: count === enlarged, fingerprint });
            }
        }
    }

    /**
     * Only runs the demos of rpixi with as many copies as will be measured, without any times. What fails has to be
     * corrected before, because a new build means that everything is measured again.
     */
    async check(demos, groups) {
        for (const demo of demos) {
            const possible = groups.filter((group) => isOurs(group) && canRun(demo, group, this.#ported));
            if (possible.length === 0) continue;
            const fingerprint = await this.fingerprintOf(demo);
            if (!demo.copies) this.#log(`  ${demo.id}: demos.toml has no number of copies yet, so there is only one`);
            for (const group of possible) {
                const run = await this.#measure(demo, group, demo.copies ?? 1, 'draws', { fingerprint });
                if (run) this.#log(`  ${run.id} ${group} works`);
            }
        }
    }

    /**
     * Compares the time per frame in parts with that of the same steps in a row, which nothing interrupts. Decides nothing
     * about rpixi, but how the demos have to be measured.
     *
     * @param options.copies - instead of the number in demos.toml
     * @returns for each demo and group `parts` and `row`, summaries of milliseconds per frame, `more`: how much longer it
     *     takes in parts, as a share, and `isApart`: whether that is too much
     */
    async compareParts(demos, groups, { copies: ownCopies } = {}) {
        const found = [];
        for (const demo of demos) {
            const [job, ...others] = timedJobsOf(demo, this.#options);
            if (others.length > 0) {
                this.#log(`  ${demo.id}: it has too few steps for parts`);
                continue;
            }
            const copies = ownCopies ?? demo.copies ?? 1;
            const id = `${demo.id}/${copies}`;
            const fingerprint = await this.fingerprintOf(demo);
            const jobs = { 'in parts': job, 'in a row': { ...job, paces: ['together'], skip: 0 } };
            const allowed = groups.filter((group) => canRun(demo, group, this.#ported));
            const times = new Map(allowed.map((group) => [group, { 'in parts': [], 'in a row': [] }]));
            for (let repetition = 1; repetition <= this.#options.repetitions; repetition++) {
                for (const group of inTurn(allowed, 0, repetition)) {
                    for (const metric of inTurn(Object.keys(jobs), 0, repetition)) {
                        const start = () => this.#bench.run(group, { demo, copies, metric: 'time', ...jobs[metric] });
                        const done = await this.#recorder.measure({ id, group, metric, repetition, fingerprint }, start, { isTimed: true });
                        if (done) times.get(group)[metric].push(done.result.frameMs);
                    }
                }
            }
            for (const [group, { 'in parts': inParts, 'in a row': inARow }] of times) {
                if (Math.min(inParts.length, inARow.length) < this.#options.repetitions) continue;
                const [parts, row] = [summarize(inParts), summarize(inARow)];
                const more = parts.median / row.median - 1;
                found.push({ id, group, parts, row, more, isApart: Math.abs(more) > SAME_IN_PARTS });
            }
        }
        return found;
    }

    async #measureCopies(demo, groups, copies, { isEnlarged, fingerprint }) {
        for (const group of groups) await this.#measure(demo, group, copies, 'draws', { fingerprint });
        const results = Object.fromEntries(groups.map((group) => [group, []]));
        const { repetitions, more } = this.#options;
        const repeat = async (list, repetition) => {
            for (const group of inTurn(list, 0, repetition)) {
                const run = await this.#measure(demo, group, copies, 'time', { repetition, fingerprint });
                if (run) results[group].push(run.result);
            }
        };
        for (let repetition = 1; repetition <= repetitions; repetition++) await repeat(groups, repetition);
        if (!isEnlarged || !more) return;
        const isComplete = (group) => results[group]?.length === repetitions;
        const close = PAIRS.filter((pair) => pair.every(isComplete) && isClose(...pair.map((group) => results[group])));
        for (let i = 1; i <= more; i++) await repeat(close.flat(), repetitions + i);
    }

    /** The groups of rpixi that do not draw what PixiJS draws. */
    async #refused(demo, groups, fingerprint) {
        const runs = groups.map((group) => {
            return { id: demo.id, group, metric: 'picture', repetition: 1, fingerprint, options: this.#options };
        });
        // What failed may only have been disturbed, or the pictures of PixiJS were out of date. So it is tried again.
        const missing = runs.filter((run) => this.#store.find(run)?.result.problem !== undefined || !this.#store.find(run));
        if (missing.length > 0) {
            const found = await this.#bench.compare(demo, missing.map(({ group }) => group));
            for (const run of missing) {
                const { problem } = found[run.group];
                const result = problem ? { problem: withoutSecrets(problem) } : {};
                this.#store.add({ ...run, time: new Date().toISOString(), result });
            }
        }
        const refused = [];
        for (const run of runs) {
            const { problem } = this.#store.find(run).result;
            if (!problem) continue;
            refused.push(run.group);
            this.#log(`  ${demo.id} ${run.group} is not measured: ${problem}`);
            this.failures.push({ id: demo.id, group: run.group, metric: 'picture', problem });
        }
        return refused;
    }

    /**
     * Finds out how many copies there have to be, which only PixiJS decides.
     *
     * @returns for each demo `copies`, `light` and `failed` for demos.toml, and `times`: milliseconds per frame by number
     *     of copies
     */
    async copies(demos) {
        const found = {};
        for (const demo of demos) {
            const fingerprint = await this.fingerprintOf(demo, { onlyPixi: true });
            const times = {};
            let start = COPIES.at(-1);
            for (const copies of COPIES) {
                const run = await this.#measure(demo, 'P-GL', copies, 'time', { fingerprint });
                if (run) times[copies] = run.result.frameMs;
                if (run && times[copies] < ENOUGH_MS) continue;
                start = copies;
                break;
            }
            // Only `findCopies` tells whether PixiJS fails with so many, or whether something else went wrong.
            const failure = times[start] === undefined ? this.failures.pop() : undefined;
            const run = { id: `${demo.id}/${start}`, metric: 'copies', fingerprint, options: this.#options };
            let result = this.#store.find(run)?.result;
            if (!result) {
                const { copies, failed } = await this.#bench.findCopies({ ...demo, measure: stepsOf(demo, this.#options) }, start);
                result = { copies, failed: failed.map((one) => ({ ...one, reason: withoutSecrets(one.reason) })) };
                this.#store.add({ ...run, time: new Date().toISOString(), result });
            }
            if (failure && !result.failed.some(({ copies }) => copies === start)) {
                this.failures.push(failure);
                continue;
            }
            const light = result.copies ? times[result.copies] < ENOUGH_MS : undefined;
            found[demo.id] = { ...result, light, times };
            const failures = result.failed.map(({ copies, reason }) => `; ${copies} fail: ${reason}`).join('');
            this.#log(`  ${demo.id}: ${result.copies ? `${result.copies} copies` : 'PixiJS cannot run it'}${failures}`);
        }
        return found;
    }
}

function describe({ id, group, repetition, result }) {
    const cpu = DEMO_VALUES.cpu(result).toFixed(3);
    return `${id} ${group} #${repetition}: ${result.frameMs.toFixed(3)} ms per frame, ${cpu} ms of the main thread`;
}
