// Goes through what has to be measured, leaves out what is done already, and repeats what was disturbed.

import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';

import { DRIVERS, fingerprint, nativeProgram, packageFiles, sizes, webDirectory } from './build.mjs';
import { SPINE_ENABLED, casesOf, pathOf, writtenScenes } from './cases.mjs';
import { GROUPS, PICTURE_OF, WITH_GPU_TIMES, isNative } from './groups.mjs';
import { HERE, NPM, PIXI } from './paths.mjs';
import { comparePictures, compareTexts } from './pictures.mjs';
import { Recorder, inTurn } from './recorder.mjs';
import { FRAME_60_FPS_MS, median, medianOf } from './stats.mjs';
import { withoutSecrets } from './store.mjs';

/** What PLAN.md asks for. */
export const FULL = {
    repetitions: 5,
    frames: 600,
    minMs: 2000,
    /** One at a time, for the time of the main thread. */
    alone: { frames: 200, minMs: 500 },
    /** For what the processes of Chrome use of the processor. */
    processes: { frames: 200, minMs: 1000 },
    warmUp: { minMs: 5000, maxMs: 30_000, segment: 60, tolerance: 0.05 },
};
/** Only shows that everything works. */
export const SMOKE = {
    repetitions: 1,
    frames: 60,
    minMs: 0,
    alone: { frames: 30, minMs: 0 },
    processes: { frames: 30, minMs: 0 },
    warmUp: { minMs: 200, maxMs: 3000, segment: 30, tolerance: 0.05 },
};
/** Frames before the picture is taken and before memory is measured. */
const STEPS = 30;

/** The smallest content there is, so that it does not matter what it is. */
const START = { id: 'start', scene: 'sprites', count: 1, params: { moves: false } };
/** What is downloaded does not depend on the scene either. */
const SIZE = { ...START, id: 'size' };

/** The optional runtime changes both the download and startup costs of rpixi. */
export function requireDefaultBuild() {
    if (SPINE_ENABLED) {
        throw new Error('Startup and download size require the default build. Unset RPIXI_BENCH_SPINE and run node benchmarks/run.mjs build.');
    }
}

export const METRICS = ['picture', 'draws', 'time', 'gpu', 'memory'];

/** What the results of today are made with. Everything else in the store is out of date. */
export async function currentFingerprints(scenes) {
    const files = new Map();
    const cases = casesOf(scenes, writtenScenes(scenes));
    if (!SPINE_ENABLED) cases.push(START, SIZE);
    return new Map(await Promise.all(cases.map(async (one) => [one.id, await fingerprintOf(one, files)])));
}

/**
 * The same for all groups, so that both sides are measured again when one of them changes. Otherwise the results of a
 * comparison could be from different days.
 *
 * @param known - fingerprints of the files of scenes, so that they are only read once
 */
async function fingerprintOf({ scene, files = {}, count, params, antialias, steps, compares, maxShare }, known) {
    const key = JSON.stringify([scene, files]);
    if (!known.has(key)) {
        const inputs = (list) => fingerprint([...list, ...Object.values(files).map(pathOf)], SPINE_ENABLED ? 'spine' : '');
        known.set(key, filesOf(scene).then(inputs));
    }
    return fingerprint([], JSON.stringify([await known.get(key), count, params, antialias, steps, compares, maxShare]));
}

/** Everything that runs for a scene, on both sides. */
export async function filesOf(scene) {
    return [...sourcesOf(scene), ...list(webDirectory(false), /\.(js|wasm)$/), await nativeProgram()];
}

/** What is not built before. */
export function sourcesOf(scene, { html = readFileSync(join(HERE, 'page/index.html'), 'utf8'), npm = NPM } = {}) {
    return [
        join(PIXI, 'pixi.min.mjs'),
        join(PIXI, 'packages/advanced-blend-modes.min.js'),
        ...pluginsOf(html)
            .filter((name) => name !== '@esotericsoftware/spine-pixi-v8' || scene === 'spine')
            .flatMap((name) => packageFiles(name, npm)),
        ...DRIVERS,
        ...list(join(HERE, 'page'), /\.(js|html)$/),
        ...list(join(HERE, 'scenes', scene), /\.js$/),
    ];
}

/** The packages that the import map of the page names besides PixiJS, because scenes need them. */
function pluginsOf(html) {
    const { imports } = JSON.parse(/<script type="importmap">([^<]*)</.exec(html)[1]);
    const names = Object.values(imports).flatMap((path) => /^\/npm\/((?:@[^/]+\/)?[^/]+)/.exec(path)?.[1] ?? []);
    return [...new Set(names)];
}

function list(directory, pattern) {
    const names = readdirSync(directory).filter((name) => pattern.test(name));
    return names.sort().map((name) => join(directory, name));
}

export class Session {
    #bench;
    #store;
    #recorder;
    #problemOf;
    #options;
    #log;
    #fingerprints = new Map();

    /**
     * @param options - `FULL` or something like it, with `headless` and `chrome`, the version. Part of what decides
     *     whether something is done already
     * @param isStrict - times only count if nothing disturbed them
     * @param problemOf - why a metric cannot be measured with a group, if the calibration has shown it
     */
    constructor({ bench, store, watcher, options, isStrict, problemOf = () => undefined, log = console.log }) {
        this.#bench = bench;
        this.#store = store;
        this.#recorder = new Recorder({ store, watcher, options, isStrict, log });
        this.#options = options;
        this.#problemOf = problemOf;
        this.#log = log;
    }

    /** What could not be measured at all. */
    get failures() {
        return this.#recorder.failures;
    }

    async fingerprintOf(one) {
        return fingerprintOf(one, this.#fingerprints);
    }

    /** See `Recorder.measure`. */
    async #measure(one, group, metric, repetition, job) {
        const fingerprint = await this.fingerprintOf(one);
        // Only told, so without it the times count all the same.
        const usedProblem = metric === 'time' ? this.#usedProblem(group) : undefined;
        const start = async () => {
            const wanted = { ...this.#jobOf(one), metric, ...job };
            if (usedProblem) delete wanted.processes;
            const result = await this.#bench.run(group, wanted);
            return usedProblem ? { ...result, usedProblem } : result;
        };
        const isTimed = ['time', 'gpu', 'start'].includes(metric);
        return this.#recorder.measure({ id: one.id, group, metric, repetition, fingerprint }, start, { isTimed });
    }

    #jobOf({ scene, count, params, antialias, files, steps = STEPS }) {
        const { frames, minMs, alone, processes, warmUp } = this.#options;
        return { scene, count, params, antialias, files, steps, frames, minMs, alone, processes, warmUp };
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
        const repeat = async (chosen, groupsOf, metric) => {
            for (let repetition = 1; repetition <= this.#options.repetitions; repetition++) {
                for (const [i, one] of chosen.entries()) {
                    for (const group of inTurn(groupsOf(one), i, repetition)) {
                        const run = await this.#measure(one, group, metric, repetition);
                        if (run) this.#log(`  ${describe(run)}`);
                    }
                }
            }
        };
        const passes = { time: all, gpu: WITH_GPU_TIMES, memory: all };
        for (const [metric, possible] of Object.entries(passes)) {
            if (!metrics.includes(metric)) continue;
            const trusted = possible.filter((group) => this.#isTrusted(metric, group, groups));
            await repeat(regular, (one) => allowed(one, trusted), metric);
            if (metric !== 'time') continue;
            // All repetitions decide together, so that either all or none of them are there.
            const brackets = cases.filter((one) => one.isBracket).sort((a, b) => a.count - b.count);
            for (const one of brackets) {
                const needed = [];
                for (const group of allowed(one, trusted)) if (await this.#isBelow60Fps(cases, one, group)) needed.push(group);
                await repeat([one], () => needed, metric);
            }
        }
    }

    #isTrusted(metric, group, groups) {
        const problem = groups.includes(group) && this.#problemOf(metric, group);
        if (problem) this.failures.push({ id: 'everything', group, metric, problem });
        else if (metric === 'time' && groups.includes(group)) {
            const usedProblem = this.#usedProblem(group);
            if (usedProblem) this.failures.push({ id: 'everything', group, metric: 'processes', problem: usedProblem });
        }
        return !problem;
    }

    /** Why it is not known what the processes of Chrome use, if the calibration has shown it. */
    #usedProblem(group) {
        return isNative(group) ? undefined : this.#problemOf('processes', group);
    }

    /** Larger numbers of objects are only needed until a group takes longer than a frame of the display. */
    async #isBelow60Fps(cases, one, group) {
        const isSmaller = (other) =>
            other.scene === one.scene && other.variant === one.variant && other.count < one.count;
        const before = cases.filter(isSmaller).sort((a, b) => b.count - a.count)[0];
        if (!before) return true;
        const fingerprint = await this.fingerprintOf(before);
        const options = this.#options;
        const times = [];
        for (let repetition = 1; repetition <= options.repetitions; repetition++) {
            const run = this.#store.find({ id: before.id, group, metric: 'time', repetition, fingerprint, options });
            if (run) times.push(run.result.frameMs);
        }
        return times.length === options.repetitions && median(times) <= FRAME_60_FPS_MS;
    }

    /** The groups that do not draw what PixiJS draws, which are not measured. */
    async #refusedGroups(one, groups) {
        const refused = [];
        const pictures = new Map();
        const pictureOf = async (group) => {
            if (!pictures.has(group)) {
                const job = { ...this.#jobOf(one), metric: 'picture' };
                pictures.set(group, await this.#bench.run(group, job));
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
                fingerprint: await this.fingerprintOf(one),
                options: this.#options,
            };
            let result = this.#store.find(run)?.result;
            // What failed may only have been disturbed, so it is tried again.
            if (!result || result.problem) {
                try {
                    const [own, other] = [await pictureOf(group), await pictureOf(model)];
                    result =
                        one.compares === 'text'
                            ? compareTexts(own, other)
                            : comparePictures(own.pixels, other.pixels, one.maxShare);
                } catch (error) {
                    result = { problem: withoutSecrets(error.message) };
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
        requireDefaultBuild();
        for (let repetition = 1; repetition <= this.#options.repetitions; repetition++) {
            for (const group of inTurn(groups, 0, repetition)) {
                const run = await this.#measure(START, group, 'start', repetition);
                if (run) this.#log(`  ${describe(run)}`);
            }
        }
    }

    async size() {
        requireDefaultBuild();
        const fingerprint = await this.fingerprintOf(SIZE);
        const run = { id: SIZE.id, metric: 'size', repetition: 1, fingerprint, options: this.#options };
        if (this.#store.find(run)) return;
        this.#store.add({ ...run, time: new Date().toISOString(), result: await sizes() });
    }
}

/** One line for whoever watches. */
function describe({ id, group, metric, repetition, result }) {
    const texts = {
        time: () => {
            const cpu = (medianOf(result.cpuUs) / 1000).toFixed(3);
            const change = result.changeMs.toFixed(3);
            const { page, gpu } = result.used ?? {};
            const used = page === undefined ? '' : `; the processes used ${page.toFixed(3)} + ${gpu.toFixed(3)} ms`;
            return `${result.frameMs.toFixed(3)} ms per frame, ${cpu} ms of the main thread, ${change} ms for changes${used}`;
        },
        gpu: () => `${(medianOf(result.gpuUs) / 1000).toFixed(3)} ms of the GPU`,
        memory: () => {
            const sizes = Object.entries(result.processes);
            return sizes.map(([name, bytes]) => `${name} ${(bytes / 1024 ** 2).toFixed(0)} MB`).join(', ');
        },
        start: () => `${result.firstFrameMs.toFixed(0)} ms until the first frame`,
    };
    return `${id} ${group} #${repetition}: ${texts[metric]()}`;
}
