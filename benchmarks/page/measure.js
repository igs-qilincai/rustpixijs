// How frames are measured. src/desktop.rs does the same.

import { awake, nap } from './gpu.js';
import { timesOfFrames } from './gpu-time.js';

/** How frames follow each other. Less than `most` are with the GPU when another one starts. */
export const PACES = {
    /** For the time per frame. */
    together: { most: 2 },
    /**
     * For the time of the main thread. As long as the browser has something to do for the frame before, it can let this
     * thread wait in the middle of drawing, which would look like work.
     */
    alone: { most: 1, isAwake: true },
    /** For what the processes use of the processor. Asking for the GPU all the time would be most of it. */
    relaxed: { most: 2, rest: nap },
};
/** Medians that differ by less than this are the same, whatever their ratio is. The clock has steps of 0.005 ms. */
const SAME_MS = 0.01;

export function median(times) {
    const sorted = times.toSorted((a, b) => a - b);
    const middle = sorted.length >> 1;
    return sorted.length % 2 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
}

/**
 * Pairs of microseconds and how many frames took so long, from the shortest time to the longest. There are thousands of
 * short frames, but they only have a few different times.
 */
export function countTimes(times) {
    const counts = new Map();
    for (const time of times) {
        const micros = Math.round(time * 1000);
        counts.set(micros, (counts.get(micros) ?? 0) + 1);
    }
    return [...counts].sort(([a], [b]) => a - b);
}

/**
 * What the driver gets about the frames at each pace.
 *
 * @param loops - `together` and `alone`, or only one of them, each with `times`: how long the calls took for each frame,
 *     `ms`: how long all of them took, until the GPU was done, and `longestMs`: the longest time between two frames
 * @returns `frameMs`, and `heldMs`: how long the calls take meanwhile, whether they work or wait. `cpuUs` is from the frames
 *     that were `alone`
 */
export function describeLoops({ together, alone }) {
    const describe = ({ times, ms, longestMs }) => ({ frames: times.length, frameMs: ms / times.length, longestMs });
    return {
        ...(together && { ...describe(together), heldMs: median(together.times) }),
        ...(alone && { cpuUs: countTimes(alone.times), alone: describe(alone) }),
    };
}

export class Measurement {
    #bench;
    #gpu;
    #step = 0;
    #underWay = [];

    constructor(bench, gpu) {
        this.#bench = bench;
        this.#gpu = gpu;
    }

    /**
     * Draws one frame, as soon as the GPU has little enough to do. Waiting for the display instead would let the
     * processor slow down, and times would be several times as long.
     *
     * @param pace - one of `PACES`
     * @returns how long the change and all of it took on this thread
     */
    async frame({ most, isAwake, rest } = PACES.together) {
        while (this.#underWay.length >= most) {
            const last = this.#underWay.shift();
            await (isAwake ? awake(last) : last);
        }
        const step = ++this.#step;
        const start = performance.now();
        this.#bench.change(step);
        const changed = performance.now();
        this.#bench.draw();
        const end = performance.now();
        this.#underWay.push(this.#gpu.finished(rest));
        return [changed - start, end - start];
    }

    async finish() {
        await Promise.all(this.#underWay.splice(0));
    }

    async frames(count) {
        for (let i = 0; i < count; i++) await this.frame();
        await this.finish();
    }

    /** Draws until the times of `segment` frames are like those of as many before, at least and at most for so long. */
    async #warmUp({ minMs, maxMs, segment, tolerance }) {
        const start = performance.now();
        let [frames, before, isSteady, ms] = [0, undefined, false, 0];
        do {
            const times = [];
            for (let i = 0; i < segment; i++) times.push((await this.frame())[1]);
            frames += segment;
            const now = median(times);
            isSteady = before !== undefined && Math.abs(now - before) <= Math.max(before * tolerance, SAME_MS);
            before = now;
            ms = performance.now() - start;
        } while (segment > 0 && ms < maxMs && !(isSteady && ms >= minMs));
        await this.finish();
        return { frames, ms: Math.round(ms), isSteady };
    }

    /** At least `frames`, and for at least `minMs`, so that one short pause is only a small part of it. */
    async #measure({ frames, minMs = 0 }, pace) {
        const [change, all] = [[], []];
        const start = performance.now();
        let [before, longestMs] = [start, 0];
        while (all.length < frames || before - start < minMs) {
            const times = await this.frame(pace);
            change.push(times[0]);
            all.push(times[1]);
            const now = performance.now();
            longestMs = Math.max(longestMs, now - before);
            before = now;
        }
        await this.finish();
        return { change, times: all, longestMs, ms: performance.now() - start };
    }

    /**
     * @param alone - `frames` and `minMs` of the frames that are drawn one at a time afterwards
     * @returns see `describeLoops`. `changeMs` covers updates. Spine also records drawing and submission.
     */
    async time({ scene, frames, minMs, alone, warmUp }) {
        const warmedUp = await this.#warmUp(warmUp);
        const together = await this.#measure({ frames, minMs }, PACES.together);
        const apart = await this.#measure(alone, PACES.alone);
        const result = { ...describeLoops({ together, alone: apart }), changeMs: median(apart.change), warmUp: warmedUp };
        // Pair the two intervals of each isolated frame before taking any medians or rounding to microseconds.
        if (scene === 'spine') result.drawMs = median(apart.times.map((total, i) => total - apart.change[i]));
        return result;
    }

    /** Draws while the driver watches what the processes use. Returns how many frames there were, and how long each took. */
    async relaxed(job) {
        const { times, ms } = await this.#measure(job, PACES.relaxed);
        return { frames: times.length, frameMs: ms / times.length };
    }

    async gpuTime({ frames, warmUp }, passes) {
        const warmedUp = await this.#warmUp(warmUp);
        passes.start();
        const times = [];
        let count = 0;
        // In parts, because there cannot be any number of queries.
        while (times.length < frames) {
            let more = 0;
            while (more < 60 && times.length + more < frames && !passes.isFull()) {
                await this.frame();
                passes.nextFrame();
                more++;
            }
            await this.finish();
            const noted = await passes.take(this.#gpu.device);
            count += noted.length;
            times.push(...timesOfFrames(noted, more));
        }
        return { gpuUs: countTimes(times), passes: count / frames, warmUp: warmedUp };
    }
}
