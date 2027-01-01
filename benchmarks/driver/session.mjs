// Goes through what has to be measured, leaves out what is done already, and repeats what was disturbed.

import { readdirSync } from 'node:fs';
import { join } from 'node:path';

import { fingerprint, nativeProgram, sizes, webDirectory } from './build.mjs';
import { problemsOf } from './conditions.mjs';
import { GROUPS, PICTURE_OF, isNative } from './groups.mjs';
import { HERE, PIXI } from './paths.mjs';
import { comparePictures } from './pictures.mjs';
import { FRAME_60_FPS_MS, median } from './stats.mjs';

/** What PLAN.md asks for. */
export const FULL = {
    repetitions: 5,
    frames: 600,
    warmUp: { minMs: 5000, maxMs: 30_000, segment: 60, tolerance: 0.05 },
};
/** Only shows that everything works. */
export const SMOKE = {
    repetitions: 1,
    frames: 60,
    warmUp: { minMs: 200, maxMs: 3000, segment: 30, tolerance: 0.05 },
};
/** Frames before the picture is taken and before memory is measured. */
const STEPS = 30;
const ATTEMPTS = 3;

/** The smallest content there is, so that it does not matter what it is. */
const START = { id: 'start', scene: 'sprites', count: 1, params: { moves: false } };

export const METRICS = ['picture', 'draws', 'time', 'gpu', 'memory'];

/** Why times cannot count, from what the page noticed itself. */
export function pausesOf({ display = [], longestMs = 0, frameMs, isVisible = true }) {
    const problems = [];
    if (!isVisible) problems.push('the page was hidden');
    if (display.includes(null)) problems.push('the display was not refreshed');
    const seen = display.filter(Boolean);
    const wrong = seen.find(({ hz }) => Math.abs(hz - 60) > 2);
    if (wrong) problems.push(`the display was refreshed ${wrong.hz.toFixed(0)} times per second instead of 60`);
    if (seen.some((one) => one.longestMs > 100)) problems.push('the display stood still');
    if (longestMs > Math.max(250, 20 * frameMs)) problems.push(`a frame took ${longestMs.toFixed(0)} ms`);
    return problems;
}

/** Repetitions start with another group every time, so that none is always measured after the same one. */
export function rotate(list, by) {
    const start = by % list.length;
    return [...list.slice(start), ...list.slice(0, start)];
}

export class Session {
    #bench;
    #store;
    #watcher;
    #options;
    #isStrict;
    #log;
    #fingerprints = new Map();
    /** What could not be measured at all. */
    failures = [];

    /**
     * @param options - `FULL` or something like it, with `headless` and `chrome`, the version. Part of what decides
     *     whether something is done already
     * @param isStrict - times only count if nothing disturbed them
     */
    constructor({ bench, store, watcher, options, isStrict, log = console.log }) {
        this.#bench = bench;
        this.#store = store;
        this.#watcher = watcher;
        this.#options = options;
        this.#isStrict = isStrict;
        this.#log = log;
    }

    /** Changes with everything that a group runs. */
    async fingerprintOf(group, scene) {
        const key = `${group} ${scene}`;
        if (!this.#fingerprints.has(key)) this.#fingerprints.set(key, await fingerprint(await filesOf(group, scene)));
        return this.#fingerprints.get(key);
    }

    /** Measures unless that is done already, and resolves to the run. `undefined` if it cannot be measured. */
    async #measure(one, group, metric, repetition, job) {
        const run = {
            id: one.id,
            group,
            metric,
            repetition,
            fingerprint: await this.fingerprintOf(group, one.scene),
            options: this.#options,
        };
        const earlier = this.#store.find(run);
        if (earlier) return earlier;
        const isTimed = ['time', 'gpu', 'start'].includes(metric);
        const isStrict = isTimed && this.#isStrict;
        for (let attempt = 1; ; attempt++) {
            if (isStrict) await this.#waitForQuiet();
            const before = isTimed ? await this.#watcher.conditions() : undefined;
            const since = Date.now();
            let result;
            const problems = [];
            try {
                result = await this.#bench.run(group, { ...this.#jobOf(one), metric, ...job });
            } catch (error) {
                problems.push(error.message);
            }
            const conditions = isTimed
                ? { before, after: await this.#watcher.conditions(), others: await this.#watcher.since(since) }
                : undefined;
            if (isStrict && result) {
                problems.push(...problemsOf(conditions.after, this.#options), ...pausesOf(result));
                if (conditions.others?.isBusy) problems.push('other programs were busy');
            }
            const isLast = attempt === ATTEMPTS;
            // A pause that is there every time belongs to what is measured.
            const isOwnPause = isLast && result && problems.every((problem) => problem.startsWith('a frame took'));
            const problem = problems.length > 0 && !isOwnPause ? problems.join('; ') : undefined;
            const done = { ...run, time: new Date().toISOString(), attempt, conditions, result, problem };
            this.#store.add(done);
            if (!problem) return done;
            this.#log(`  ${one.id} ${group} ${metric}: ${problem}`);
            if (isLast || !isStrict) {
                this.failures.push({ id: one.id, group, metric, problem });
                return undefined;
            }
        }
    }

    #jobOf({ scene, count, params, steps = STEPS }) {
        const { frames, warmUp } = this.#options;
        return { scene, count, params, steps, frames, warmUp };
    }

    async #waitForQuiet() {
        for (let hasWaited = false; ; hasWaited = true) {
            await this.#watcher.quiet(() => this.#log('  waiting for other programs'));
            const problems = problemsOf(await this.#watcher.conditions(), this.#options);
            if (problems.length === 0) return;
            if (!problems.every((problem) => problem.includes('hot'))) {
                throw new Error(`${problems.join('; ')}. What is done so far is kept`);
            }
            if (!hasWaited) this.#log('  waiting for the machine to cool down');
            await new Promise((resolve) => setTimeout(resolve, 10_000));
        }
    }

    /**
     * @param cases - from cases.mjs
     * @param metrics - some of `METRICS`. Pictures are always compared first
     */
    async scenes(cases, groups, metrics) {
        const refused = new Set();
        for (const one of cases) {
            for (const group of await this.#refusedGroups(one, groups)) refused.add(`${one.id} ${group}`);
        }
        const all = Object.keys(GROUPS);
        const allowed = (one, possible) =>
            possible.filter((group) => groups.includes(group) && !refused.has(`${one.id} ${group}`));
        const regular = cases.filter((one) => !one.isBracket);

        if (metrics.includes('draws')) {
            for (const one of cases) for (const group of allowed(one, all)) await this.#draws(one, group);
        }
        // Nothing else may run while times are measured.
        await this.#bench.close();
        const passes = {
            time: [cases, all],
            gpu: [regular, ['P-GPU', 'R-GPU']],
            memory: [regular, all],
        };
        for (const [metric, [chosen, possible]] of Object.entries(passes)) {
            if (!metrics.includes(metric)) continue;
            for (let repetition = 1; repetition <= this.#options.repetitions; repetition++) {
                for (const [i, one] of chosen.entries()) {
                    const list = allowed(one, possible);
                    for (const group of list.length > 0 ? rotate(list, i + repetition) : []) {
                        if (one.isBracket && !(await this.#isBelow60Fps(cases, one, group, repetition))) continue;
                        const run = await this.#measure(one, group, metric, repetition);
                        if (run) this.#log(`  ${describe(run)}`);
                    }
                }
            }
        }
    }

    /** Larger numbers of objects are only needed until a group takes longer than a frame of the display. */
    async #isBelow60Fps(cases, one, group, repetition) {
        const isSmaller = (other) =>
            other.scene === one.scene && other.variant === one.variant && other.count < one.count;
        const before = cases.filter(isSmaller).sort((a, b) => b.count - a.count)[0];
        if (!before) return true;
        const fingerprint = await this.fingerprintOf(group, one.scene);
        const options = this.#options;
        const run = this.#store.find({ id: before.id, group, metric: 'time', repetition, fingerprint, options });
        return run !== undefined && run.result.frameMs <= FRAME_60_FPS_MS;
    }

    /** The groups that do not draw what PixiJS draws, which are not measured. */
    async #refusedGroups(one, groups) {
        const refused = [];
        const pictures = new Map();
        const pictureOf = async (group) => {
            if (!pictures.has(group)) {
                const job = { ...this.#jobOf(one), metric: 'picture' };
                pictures.set(group, (await this.#bench.run(group, job)).pixels);
            }
            return pictures.get(group);
        };
        for (const group of groups.filter((group) => PICTURE_OF[group])) {
            const model = PICTURE_OF[group];
            const run = {
                id: one.id,
                group,
                metric: 'picture',
                repetition: 1,
                fingerprint: await this.fingerprintOf(group, one.scene),
                model: await this.fingerprintOf(model, one.scene),
                options: this.#options,
            };
            let result = this.#store.find(run)?.result;
            if (!result) {
                try {
                    result = comparePictures(await pictureOf(group), await pictureOf(model));
                } catch (error) {
                    result = { problem: error.message };
                }
                this.#store.add({ ...run, time: new Date().toISOString(), result });
            }
            if (!result.problem) continue;
            this.#log(`  ${one.id} ${group} is not measured: ${result.problem}`);
            this.failures.push({ id: one.id, group, metric: 'picture', problem: result.problem });
            refused.push(group);
        }
        return refused;
    }

    async #draws(one, group) {
        // The first frames create things.
        const run = await this.#measure(one, group, 'draws', 1, { frames: 10 });
        const wrong = run?.result.counts?.find(({ all, stats }) => stats !== undefined && stats !== all);
        if (!wrong) return;
        const problem = `the browser got ${wrong.all} draw calls, but rpixi counts ${wrong.stats}`;
        this.#log(`  ${one.id} ${group}: ${problem}`);
        this.failures.push({ id: one.id, group, metric: 'draws', problem });
    }

    /** How long it takes until something is there, each time in a new Chrome. */
    async start(groups) {
        for (let repetition = 1; repetition <= this.#options.repetitions; repetition++) {
            for (const group of rotate(groups, repetition)) {
                const run = await this.#measure(START, group, 'start', repetition);
                if (run) this.#log(`  ${describe(run)}`);
            }
        }
    }

    async size() {
        const files = ['benchmarks_bg.wasm', 'benchmarks.js'].map((name) => join(webDirectory(false), name));
        const run = {
            id: 'size',
            metric: 'size',
            repetition: 1,
            fingerprint: await fingerprint(files),
            options: this.#options,
        };
        if (this.#store.find(run)) return;
        this.#store.add({ ...run, time: new Date().toISOString(), result: await sizes() });
    }
}

async function filesOf(group, scene) {
    if (isNative(group)) return [await nativeProgram()];
    const list = (directory, pattern) => {
        const names = readdirSync(directory).filter((name) => pattern.test(name));
        return names.sort().map((name) => join(directory, name));
    };
    const page = list(join(HERE, 'page'), /\.(js|html)$/);
    const directory = join(HERE, 'scenes', scene);
    if (GROUPS[group].engine === 'pixi') return [join(PIXI, 'pixi.min.mjs'), ...page, ...list(directory, /\.js$/)];
    return [...list(webDirectory(false), /\.(js|wasm)$/), ...page, ...list(directory, /^input\.js$/)];
}

/** One line for whoever watches. */
function describe({ id, group, metric, repetition, result }) {
    const texts = {
        time: () => {
            const cpu = (median(result.cpuUs) / 1000).toFixed(3);
            return `${result.frameMs.toFixed(3)} ms per frame, ${cpu} ms of the processor`;
        },
        gpu: () => `${(median(result.gpuUs) / 1000).toFixed(3)} ms of the GPU`,
        memory: () => {
            const sizes = Object.entries(result.processes);
            return sizes.map(([name, bytes]) => `${name} ${(bytes / 1024 ** 2).toFixed(0)} MB`).join(', ');
        },
        start: () => `${result.firstFrameMs.toFixed(0)} ms until the first frame`,
    };
    return `${id} ${group} #${repetition}: ${texts[metric]()}`;
}
