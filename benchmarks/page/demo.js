// Measures a demo of the website in the page that tests/demos has for it. The driver adds this to the page before anything
// else runs, because the page replaces the clocks. src/demo.rs does the same on the desktop.

import { now, pause, turn, watchDisplay } from './clock.js';
import { countDraws } from './draws.js';
import { Gpu, awake, watchDevices } from './gpu.js';
import { ALONE, UNDER_WAY, countTimes, median } from './measure.js';

/**
 * In every second part, frames are drawn one at a time, for the time of the main thread. The others are for the time per
 * frame. They take turns, because a demo does not do the same all the time.
 */
const PARTS = 6;

/**
 * @param job.metric - `time` or `draws`
 * @param job.engine - `pixi` or `rpixi`
 * @param job.backend - `webgpu` or `webgl2`
 * @param job.first - the first step that is measured. Those before are for warming up
 * @param job.last - the last step
 * @returns what has to be called to measure
 */
export function watchDemo(job) {
    watchDevices([]);
    const draws = job.metric === 'draws' ? countDraws() : undefined;
    return () => run(job, draws);
}

/** What does not belong to the time: input, loading, and seeking in videos. */
export class Waiting {
    /** Without the time in which the GPU still had work. */
    ms = 0;
    #engine;
    #underWay;

    constructor(engine, underWay) {
        this.#engine = engine;
        this.#underWay = underWay;
    }

    /**
     * @param start - starts it in the page. What it does before it returns belongs to the waiting as well. The page of rpixi
     *     never does anything before, because futures only run in the next microtask
     * @param turns - how many other tasks the page of PixiJS lets run before it resolves, if nothing has to be waited
     *     for. That of rpixi resolves at once. The GPU works in the meantime, and nobody counts the time. So there are as
     *     many turns for both
     */
    async for(start, turns) {
        const before = now();
        let isReady = false;
        const done = start().then(() => (isReady = true));
        const own = this.#engine === 'pixi' ? turns : 2 * turns;
        for (let i = 0; i < own + 1; i++) await turn();
        let workedMs = 0;
        if (!isReady) {
            // Otherwise the GPU would finish its frames while nobody counts.
            const since = now();
            await Promise.all(this.#underWay.splice(0));
            workedMs = now() - since;
        }
        await done;
        this.ms += now() - before - workedMs;
    }
}

async function run({ metric, engine, backend, first, last }, draws) {
    while (!globalThis.demo) await pause(5);
    const { demo } = globalThis;
    await demo.ready;
    const input = JSON.parse(new URLSearchParams(location.search).get('input') ?? '[]');
    // The page of PixiJS knows which canvas it is. That of rpixi only has one.
    const canvas = globalThis.demoShell?.view.canvas ?? document.querySelector('canvas');
    const gpu = new Gpu(canvas, backend);
    const display = metric === 'time' ? [await watchDisplay()] : undefined;

    const underWay = [];
    const waiting = new Waiting(engine, underWay);
    const [held, cpu, counts] = [[], [], []];
    const frames = last + 1 - first;
    const partOf = (step) => Math.floor(((step - first) * PARTS) / frames);
    let [ms, longestMs, part] = [0, 0, undefined];
    const endPart = async () => {
        await Promise.all(underWay.splice(0));
        if (part) ms += now() - part.start - (waiting.ms - part.waitedMs);
        part = undefined;
    };
    for (let step = 1; step <= last; step++) {
        const most = partOf(step) % 2 === 1 ? ALONE : UNDER_WAY;
        if (step >= first && partOf(step) !== partOf(step - 1)) {
            await endPart();
            if (step === first) [waiting.ms, longestMs] = [0, 0];
            if (most === UNDER_WAY) part = { start: now(), waitedMs: waiting.ms };
        }
        const [before, waitedBefore] = [now(), waiting.ms];
        const events = input.filter((event) => event.step <= step && step <= (event.until ?? event.step));
        await waiting.for(() => demo.prepare(step), events.length);
        while (underWay.length >= most) await (most === ALONE ? awake(underWay.shift()) : underWay.shift());
        draws?.reset();
        const drawing = now();
        demo.frame();
        const drawn = now();
        underWay.push(gpu.finished());
        if (draws && step >= first) counts.push({ ...draws.counts });
        await waiting.for(() => demo.settled(), 1);
        longestMs = Math.max(longestMs, now() - before - (waiting.ms - waitedBefore));
        if (step >= first) (most === ALONE ? cpu : held).push(drawn - drawing);
    }
    await endPart();
    display?.push(await watchDisplay());

    const { errors, backends } = await globalThis.demoWitness.finish();
    errors.push(...gpu.errors());
    if (backends.join() !== backend) errors.push(`it draws with ${backends.join(' and ') || 'nothing'}`);
    if (errors.length > 0) throw new Error([...new Set(errors)].join('; '));
    if (draws) return { counts };
    const isVisible = document.visibilityState === 'visible';
    return {
        frames,
        frameMs: ms / held.length,
        heldMs: median(held),
        longestMs,
        waitedMs: waiting.ms / frames,
        cpuUs: countTimes(cpu),
        display,
        isVisible,
    };
}
