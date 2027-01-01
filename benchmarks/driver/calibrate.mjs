// Shows that what is measured can be trusted: known differences have to be found, and as large as they are.

import { fingerprint } from './build.mjs';
import { WITH_GPU_TIMES, isNative } from './groups.mjs';
import { filesOf } from './session.mjs';
import { expectedOf, median, medianOf } from './stats.mjs';

const DELAY_MS = 2;
/** What only the GPU has to do may hardly make the main thread take longer, or its time would have waiting in it. */
const MOST_PERCENT = 5;
const EXTRA_MB = 64;
const PASSES = 3;
/** So much longer between frames that the GPU has nothing to do for a while. */
const IDLE_MS = 8;
/** Jobs never have different numbers of steps before memory is measured. */
const STEPS = 30;

const VALUES = {
    frame: (result) => result.frameMs,
    cpu: (result) => medianOf(result.cpuUs) / 1000,
    page: (result) => result.used.page,
    gpu: (result) => medianOf(result.gpuUs) / 1000,
    memory: (result) => result.processes.renderer / 1024 ** 2,
};

/** What was right in the evening does not have to be right in the morning. */
const VALID_MS = 12 * 3_600_000;

export const isOutdated = (calibration, now = Date.now()) => now - Date.parse(calibration.time) > VALID_MS;

/**
 * Calibrates, and once more the groups with which something was wrong. They would be left out for the rest of the night
 * otherwise, and it may only have been disturbed.
 *
 * @param calibrateNow - gets groups, and resolves to what was wrong, each with `group`
 * @returns what is still wrong
 */
export async function calibrateTwice(groups, calibrateNow) {
    const failed = new Set((await calibrateNow(groups)).map(({ group }) => group));
    return failed.size > 0 ? calibrateNow([...failed]) : [];
}

/** Whether two calibrations are about the same build, browser and rules. */
const isAlike = (a, b) =>
    a?.fingerprint === b.fingerprint && a.isTrial === b.isTrial && JSON.stringify(a.options) === JSON.stringify(b.options);

/** Keeps what every calibration of this build has found, so that nobody can repeat one without the report saying so. */
export function withHistory(calibration, last, groups, failures) {
    const problems = failures.map(({ group, metric, problem }) => ({ group, metric, problem: problem.split('\n')[0] }));
    return { ...calibration, history: [...((isAlike(last, calibration) && last.history) || []), { time: calibration.time, groups, problems }] };
}

/** Changes with everything that a calibration runs. */
export async function calibrationFingerprint() {
    const files = await Promise.all(['fill', 'sprites'].map(filesOf));
    return fingerprint([...new Set(files.flat())]);
}

/**
 * Why a metric cannot be measured with a group, or `undefined`.
 *
 * @param calibration - the last one, or `undefined`
 * @param build - what would be measured now: its `fingerprint`, and the version of `chrome`
 */
export function problemOf(calibration, build, metric, group, now = Date.now()) {
    if (calibration?.fingerprint !== build.fingerprint || calibration.options.chrome !== build.chrome) {
        return 'this build is not calibrated with this browser; run the command calibrate first';
    }
    if (calibration.isTrial) return 'the calibration was only tried out; run the command calibrate again';
    if (isOutdated(calibration, now)) return 'the calibration is too old; run the command calibrate again';
    const checks = calibration.checks.filter((one) => one.group === group && one.metric === metric);
    const wrong = checks.find((one) => !one.isRight);
    if (wrong) return `the calibration has failed: ${wrong.name}, ${wrong.value.toFixed(2)} instead of ${expectedOf(wrong)}`;
    // Nothing is known about how the memory of the desktop is counted, and it is not compared with anything.
    return checks.length > 0 || metric === 'memory' ? undefined : 'this group is not calibrated';
}

/**
 * Adds what an earlier calibration says about the metrics of groups that this one did not measure, because it was not
 * asked to or because something disturbed it. Only if it is about the same build and browser and was made in the same
 * way, and not if it is too old, or the result would be as old and never valid. What this one has found counts, also if
 * it is wrong. Each check keeps its own `time`.
 */
export function withOthers(calibration, last, now = Date.now()) {
    if (!isAlike(last, calibration) || isOutdated(last, now)) return calibration;
    const isNew = ({ metric, group }) => calibration.checks.some((one) => one.metric === metric && one.group === group);
    const checks = last.checks.filter((check) => !isNew(check));
    if (checks.length === 0) return calibration;
    const medians = { ...last.medians };
    for (const [group, jobs] of Object.entries(calibration.medians)) {
        medians[group] = { ...medians[group] };
        // The same job can be measured for several metrics.
        for (const [job, values] of Object.entries(jobs)) medians[group][job] = { ...medians[group][job], ...values };
    }
    return {
        ...calibration,
        // All of it is as old as the oldest part.
        time: last.time,
        checks: [...checks, ...calibration.checks],
        floor: { ...last.floor, ...calibration.floor },
        idle: { ...calibration.idle, factors: { ...last.idle.factors, ...calibration.idle.factors } },
        medians,
    };
}

/**
 * @param recorder - see recorder.mjs. What is measured counts by the same rules as everything else
 * @param fingerprint - that of `calibrationFingerprint`, unless it is given
 * @returns `checks`, each with `isRight`, `floor`: what a frame with one sprite takes in each group, `idle`: how much longer
 *     the GPU takes for the same when it has to wait, and `medians` of all jobs. What could not be measured is missing
 */
export async function calibrate({ recorder, bench, groups, options, fingerprint, log = console.log }) {
    const { frames, minMs, alone, processes, warmUp } = options;
    const own = fingerprint ?? (await calibrationFingerprint());
    const time = new Date().toISOString();
    const checks = [];
    const medians = {};
    /** @param rule - `expected` and `tolerance`, a share of it, or `most` */
    const check = (metric, name, group, value, rule) => {
        const { expected, tolerance, most } = rule;
        const isRight = most === undefined ? Math.abs(value - expected) <= expected * tolerance : value <= most;
        checks.push({ metric, name, group, value, ...rule, isRight, time });
        log(`  ${isRight ? 'right' : 'WRONG'}: ${name}, ${group}: ${value.toFixed(2)} instead of ${expectedOf(rule)}`);
    };
    /** The medians of some passes, in turn for the jobs, so that all see the same conditions. Nothing if one of them fails. */
    const measure = async (group, metric, jobs) => {
        const results = Object.fromEntries(Object.keys(jobs).map((name) => [name, []]));
        for (let pass = 1; pass <= PASSES; pass++) {
            for (const [name, job] of Object.entries(jobs)) {
                const start = () => bench.run(group, { frames, minMs, alone, processes, warmUp, steps: STEPS, ...job, metric });
                const run = { id: `calibration/${name}`, group, metric, repetition: pass, fingerprint: `${own} ${time}` };
                const done = await recorder.measure(run, start, { isTimed: metric !== 'memory' });
                if (!done) return [];
                results[name].push(done.result);
            }
        }
        const ofTime = isNative(group) ? ['frame', 'cpu'] : ['frame', 'cpu', 'page'];
        const names = { time: ofTime, gpu: ['gpu'], memory: ['memory'] }[metric];
        return Object.keys(jobs).map((name) => {
            const values = Object.fromEntries(names.map((value) => [value, median(results[name].map(VALUES[value]))]));
            Object.assign(((medians[group] ??= {})[name] ??= {}), values);
            return values;
        });
    };

    const fill = (count) => ({ scene: 'fill', params: {}, count });
    // Enough for the GPU to always wait for the processor.
    const sprites = { scene: 'sprites', params: { moves: true }, count: 10_000 };
    const floor = {};
    for (const group of groups) {
        const [least, once, twice, plain, delayed] = await measure(group, 'time', {
            'one sprite': { scene: 'sprites', params: { moves: false }, count: 1 },
            'fill/200': fill(200),
            'fill/400': fill(400),
            sprites,
            'sprites, later': { ...sprites, delayMs: DELAY_MS },
        });
        if (!least) continue;
        floor[group] = least;
        log(`  ${group}: one sprite takes ${least.frame.toFixed(3)} ms per frame, and ${least.cpu.toFixed(3)} ms of the main thread`);
        const delay = { expected: DELAY_MS, tolerance: 0.1 };
        check('time', 'twice as many pixels take x times as long', group, twice.frame / once.frame, { expected: 2, tolerance: 0.1 });
        const added = (100 * (twice.cpu - once.cpu)) / (twice.frame - once.frame);
        check('time', 'of what twice as many pixels add, x % is time of the main thread', group, added, { most: MOST_PERCENT });
        check('time', 'a delay of 2 ms is x ms of the main thread', group, delayed.cpu - plain.cpu, delay);
        check('time', 'a delay of 2 ms makes frames x ms longer', group, delayed.frame - plain.frame, delay);
        if (isNative(group)) continue;
        check('processes', 'with a delay of 2 ms, the process of the page uses x ms more', group, delayed.page - plain.page, delay);
    }
    // Not a check, because it only tells how far the times of the GPU depend on something else than its work.
    const idle = { ms: IDLE_MS, factors: {} };
    for (const group of groups.filter((group) => WITH_GPU_TIMES.includes(group))) {
        const [once, twice, later] = await measure(group, 'gpu', {
            'fill/200': fill(200),
            'fill/400': fill(400),
            'fill/200, later': { ...fill(200), delayMs: IDLE_MS },
        });
        if (!once) continue;
        check('gpu', 'twice as many pixels take the GPU x times as long', group, twice.gpu / once.gpu, { expected: 2, tolerance: 0.1 });
        idle.factors[group] = later.gpu / once.gpu;
        log(`  ${group}: with ${IDLE_MS} ms more between frames, the GPU takes ${idle.factors[group].toFixed(2)} times as long`);
    }
    for (const group of groups.filter((group) => !isNative(group))) {
        const extra = ['extraArrayMb', 'extraWasmMb'].map((kind) => [kind, { ...sprites, [kind]: EXTRA_MB }]);
        const [without, ...including] = await measure(group, 'memory', { sprites, ...Object.fromEntries(extra) });
        for (const [i, [kind]] of without ? extra.entries() : []) {
            const name = `${EXTRA_MB} MB more are x MB more, ${kind}`;
            check('memory', name, group, including[i].memory - without.memory, { expected: EXTRA_MB, tolerance: 0.15 });
        }
    }
    return { fingerprint: own, time, options, checks, floor, idle, medians };
}
