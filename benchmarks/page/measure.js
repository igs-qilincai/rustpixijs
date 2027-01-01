// How frames are measured. src/desktop.rs does the same.

import { timesOfFrames } from './gpu-time.js';

/** No more frames than these are with the GPU at any time. */
export const UNDER_WAY = 2;
/** Medians that differ by less than this are the same, whatever their ratio is. The clock has steps of 0.005 ms. */
const SAME_MS = 0.01;

function median(times) {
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
     * Draws one frame, as soon as the GPU has less than two to do. Waiting for the display instead would let the
     * processor slow down, and times would be several times as long.
     *
     * @returns how long the change and all of it took on this thread
     */
    async frame() {
        while (this.#underWay.length >= UNDER_WAY) await this.#underWay.shift();
        const step = ++this.#step;
        const start = performance.now();
        this.#bench.change(step);
        const changed = performance.now();
        this.#bench.draw();
        const end = performance.now();
        this.#underWay.push(this.#gpu.finished());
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
    async time({ frames, minMs = 0, warmUp }) {
        const warmedUp = await this.#warmUp(warmUp);
        const [change, cpu] = [[], []];
        const start = performance.now();
        let [before, longestMs] = [start, 0];
        while (cpu.length < frames || before - start < minMs) {
            const [changed, all] = await this.frame();
            change.push(changed);
            cpu.push(all);
            const now = performance.now();
            longestMs = Math.max(longestMs, now - before);
            before = now;
        }
        await this.finish();
        const frameMs = (performance.now() - start) / cpu.length;
        const changeMs = median(change);
        return { frames: cpu.length, frameMs, longestMs, cpuUs: countTimes(cpu), changeMs, warmUp: warmedUp };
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
