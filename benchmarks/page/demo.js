// Measures a demo of the website in the page that tests/demos has for it. The driver adds this to the page before anything
// else runs, because the page replaces the clocks. src/demo.rs does the same on the desktop.

import { now, pause, turn, watchDisplay } from './clock.js';
import { countDraws } from './draws.js';
import { Gpu, awake, watchDevices } from './gpu.js';
import { PACES, describeLoops } from './measure.js';

/**
 * @param job.metric - `time` or `draws`
 * @param job.engine - `pixi` or `rpixi`
 * @param job.backend - `webgpu` or `webgl2`
 * @param job.first - the first step that is measured. Those before are for warming up
 * @param job.last - the last step
 * @param job.paces - the steps are divided into as many parts, and each has one of `PACES`
 * @param job.skip - how many steps at the beginning of each part do not count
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

/** The ordinary demo pages keep their own settings unless measured here. */
export function suspendGc(engine, demo, shell) {
    let enabled;
    if (engine === 'pixi') {
        const { gc } = shell.view.renderer;
        if (typeof gc?.enabled !== 'boolean') throw new Error('the demo renderer has no resource collector');
        gc.enabled = false;
        enabled = gc.enabled;
    } else {
        enabled = demo.suspendGc();
    }
    if (enabled !== false) throw new Error('scheduled resource collection is still enabled');
    return enabled;
}

async function run({ metric, engine, backend, first, last, paces, skip = 0 }, draws) {
    while (!globalThis.demo) await pause(5);
    const { demo } = globalThis;
    await demo.ready;
    const scheduledGc = suspendGc(engine, demo, globalThis.demoShell);
    const input = JSON.parse(new URLSearchParams(location.search).get('input') ?? '[]');
    // The page of PixiJS knows which canvas it is. That of rpixi only has one.
    const canvas = globalThis.demoShell?.view.canvas ?? document.querySelector('canvas');
    const gpu = new Gpu(canvas, backend);
    const display = metric === 'time' ? [await watchDisplay()] : undefined;

    const underWay = [];
    const waiting = new Waiting(engine, underWay);
    const counts = [];
    const loops = Object.fromEntries(paces.map((pace) => [pace, { times: [], ms: 0, longestMs: 0 }]));
    const steps = last + 1 - first;
    // Of the part that counts at the moment, if there is one.
    let [loop, start, waitedMs] = [undefined, 0, 0];
    const endPart = async () => {
        await Promise.all(underWay.splice(0));
        if (loop) loop.ms += now() - start - (waiting.ms - waitedMs);
        loop = undefined;
    };
    for (let step = 1; step <= last; step++) {
        // Warming up is like the first part.
        const part = Math.max(0, Math.floor(((step - first) * paces.length) / steps));
        const pace = PACES[paces[part]];
        const since = step - first - Math.ceil((part * steps) / paces.length);
        if (since === 0 || since === skip) {
            await endPart();
            if (step === first) waiting.ms = 0;
            if (since === skip) [loop, start, waitedMs] = [loops[paces[part]], now(), waiting.ms];
        }
        const [before, waitedBefore] = [now(), waiting.ms];
        const events = input.filter((event) => event.step <= step && step <= (event.until ?? event.step));
        await waiting.for(() => demo.prepare(step), events.length);
        while (underWay.length >= pace.most) await (pace.isAwake ? awake(underWay.shift()) : underWay.shift());
        draws?.reset();
        const drawing = now();
        demo.frame();
        const drawn = now();
        underWay.push(gpu.finished());
        if (draws && step >= first) counts.push({ ...draws.counts });
        await waiting.for(() => demo.settled(), 1);
        if (!loop) continue;
        loop.times.push(drawn - drawing);
        loop.longestMs = Math.max(loop.longestMs, now() - before - (waiting.ms - waitedBefore));
    }
    await endPart();
    display?.push(await watchDisplay());

    const { errors, backends } = await globalThis.demoWitness.finish();
    errors.push(...gpu.errors());
    if (backends.join() !== backend) errors.push(`it draws with ${backends.join(' and ') || 'nothing'}`);
    if (errors.length > 0) throw new Error([...new Set(errors)].join('; '));
    if (draws) return { counts, scheduledGc };
    const isVisible = document.visibilityState === 'visible';
    return { ...describeLoops(loops), waitedMs: waiting.ms / steps, display, isVisible, scheduledGc };
}
