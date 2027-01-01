// What the page does, with a GPU, a context and classes of WebGPU that are not real.

import assert from 'node:assert/strict';
import { test } from 'node:test';

import { medianOf } from '../driver/stats.mjs';
import { countDraws } from '../page/draws.js';
import { Gpu } from '../page/gpu.js';
import { timePasses, timesOfFrames } from '../page/gpu-time.js';
import { Measurement, countTimes } from '../page/measure.js';

const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** Needs `gpuMs` for each frame, one after the other, and remembers how many were waiting when the next one started. */
function pretend({ gpuMs = 2, changeMs = 0 } = {}) {
    let [waiting, last] = [0, Promise.resolve()];
    const seen = { most: 0, steps: [], drawn: 0, done: 0 };
    const bench = {
        change(step) {
            seen.most = Math.max(seen.most, waiting);
            seen.steps.push(step);
            for (const start = performance.now(); performance.now() - start < changeMs; );
        },
        draw: () => seen.drawn++,
    };
    const finished = () => {
        waiting++;
        last = last.then(() => pause(gpuMs)).then(() => {
            waiting--;
            seen.done++;
        });
        return last;
    };
    return { seen, measurement: new Measurement(bench, { finished }) };
}

const framesOf = (counted) => counted.reduce((sum, [, count]) => sum + count, 0);
const NO_WARM_UP = { minMs: 0, maxMs: 0, segment: 0, tolerance: 0 };

test('a frame starts when less than two are with the GPU, and the time includes all of them', async () => {
    const { seen, measurement } = pretend({ gpuMs: 5 });
    const { frameMs, cpuUs } = await measurement.time({ frames: 20, warmUp: NO_WARM_UP });
    assert.equal(seen.most, 1);
    assert.equal(seen.done, 20);
    assert.equal(framesOf(cpuUs), 20);
    assert.ok(frameMs >= 5, `${frameMs}`);
});

test('changes and drawing belong to the time of the processor, and waiting does not', async () => {
    const { seen, measurement } = pretend({ gpuMs: 10, changeMs: 2 });
    const { changeMs, cpuUs } = await measurement.time({ frames: 10, warmUp: NO_WARM_UP });
    assert.ok(changeMs >= 2 && changeMs < 5, `${changeMs}`);
    assert.ok(cpuUs.every(([time]) => time >= 2000) && medianOf(cpuUs) < 8000, `${cpuUs}`);
    assert.equal(seen.drawn, 10);
    assert.deepEqual(seen.steps, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
});

test('short frames are measured for long enough', async () => {
    const { measurement } = pretend({ gpuMs: 0 });
    const start = performance.now();
    const { frames, cpuUs, frameMs } = await measurement.time({ frames: 2, minMs: 100, warmUp: NO_WARM_UP });
    assert.ok(performance.now() - start >= 100);
    assert.equal(framesOf(cpuUs), frames);
    assert.ok(frames > 2 && frameMs * frames >= 99);
});

test('warming up takes as long as it says', async () => {
    const warmUp = { minMs: 60, maxMs: 1000, segment: 3, tolerance: 10 };
    const steady = await pretend({ changeMs: 1 }).measurement.time({ frames: 1, warmUp });
    assert.ok(steady.warmUp.isSteady && steady.warmUp.ms >= 60 && steady.warmUp.ms < 500, JSON.stringify(steady.warmUp));
});

test('a fence is asked until the GPU has reached it', async () => {
    let asked = 0;
    const gl = {
        SIGNALED: 1,
        fenceSync: () => 'sync',
        flush() {},
        getSyncParameter: () => (++asked > 3 ? 1 : 0),
        isContextLost: () => false,
        deleteSync() {},
    };
    await new Gpu({ getContext: () => gl }, 'webgl2').finished();
    assert.equal(asked, 4);
});

test('queries are only made once the time counts', () => {
    const noted = [];
    let sets = 0;
    globalThis.GPUDevice = class {
        createCommandEncoder() {
            return new GPUCommandEncoder();
        }
        createQuerySet() {
            return { id: ++sets };
        }
    };
    globalThis.GPUCommandEncoder = class {
        beginRenderPass(descriptor) {
            noted.push(descriptor.timestampWrites?.beginningOfPassWriteIndex);
        }
        beginComputePass() {}
    };
    const passes = timePasses();
    const draw = () => new GPUDevice().createCommandEncoder().beginRenderPass({});
    for (let i = 0; i < 5000; i++) draw();
    assert.equal(sets, 0);
    passes.start();
    noted.length = 0;
    for (let i = 0; i < 2049; i++) draw();
    assert.equal(sets, 2);
    assert.deepEqual([noted[0], noted[1], noted[2047], noted[2048]], [0, 2, 4094, 0]);
});

test('the time of passes that overlap counts once', () => {
    const passes = [
        { frame: 0, begin: 0n, end: 4_000_000n },
        { frame: 0, begin: 3_000_000n, end: 5_000_000n },
        { frame: 1, begin: 4_000_000n, end: 8_000_000n },
        { frame: 1, begin: 9_000_000n, end: 10_000_000n },
    ];
    assert.deepEqual(timesOfFrames(passes, 2), [5, 4]);
    assert.throws(() => timesOfFrames([{ frame: 0, begin: 2n, end: 1n }], 1), /before it began/);
});

test('draw calls are counted, also those of bundles each time that they are used', () => {
    class Encoder {
        draw() {}
        drawIndexed() {}
    }
    globalThis.GPURenderPassEncoder = class extends Encoder {
        draw() {}
        drawIndexed() {}
        executeBundles() {}
    };
    globalThis.GPURenderBundleEncoder = class extends Encoder {
        draw() {}
        drawIndexed() {}
        finish() {
            return {};
        }
    };
    const draws = countDraws();
    const bundling = new GPURenderBundleEncoder();
    bundling.drawIndexed(6);
    bundling.draw(3, 10);
    const bundle = bundling.finish();
    const pass = new GPURenderPassEncoder();
    pass.executeBundles([bundle, bundle]);
    pass.drawIndexed(6, 2);
    pass.draw(3);
    assert.deepEqual(draws.counts, { all: 6, indexed: 3, instanced: 3, bundled: 4, passes: 0 });
    draws.reset();
    assert.equal(draws.counts.all, 0);
});

/** How many tasks page/clock.js has let run. */
let turns = 0;

test('both pages let other tasks run equally often, and the GPU only works for free if nothing has to be waited for', async () => {
    globalThis.requestAnimationFrame = (callback) => setTimeout(() => callback(performance.now()), 1);
    globalThis.MessageChannel = class {
        port1 = Object.assign(new EventTarget(), { start() {} });
        port2 = {
            postMessage: () => {
                turns++;
                setImmediate(() => this.port1.dispatchEvent(new Event('message')));
            },
        };
    };
    const { Waiting } = await import('../page/demo.js');
    const { turn } = await import('../page/clock.js');
    const ofPixi = async (count) => {
        for (let i = 0; i < count; i++) await turn();
    };
    const turnsOf = async (engine, ready) => {
        turns = 0;
        await ready(new Waiting(engine, []));
        return turns;
    };
    for (const count of [0, 1, 3]) {
        const pixi = await turnsOf('pixi', (waiting) => waiting.for(() => ofPixi(count), count));
        const rpixi = await turnsOf('rpixi', (waiting) => waiting.for(() => Promise.resolve(), count));
        assert.equal(rpixi, pixi, `${count}`);
    }

    const underWay = [pause(1)];
    const quick = new Waiting('rpixi', underWay);
    await quick.for(() => Promise.resolve(), 1);
    assert.equal(underWay.length, 1);
    const loaded = Promise.withResolvers();
    // Only starts when it is waited for, and loading takes longer.
    const gpu = { then: (resolve) => pause(30).then(() => (resolve(), pause(10))).then(loaded.resolve) };
    // Only if nobody waits for the GPU.
    const late = setTimeout(loaded.resolve, 1000);
    const slow = new Waiting('rpixi', [gpu]);
    const start = performance.now();
    await slow.for(() => loaded.promise, 1);
    const all = performance.now() - start;
    clearTimeout(late);
    assert.ok(slow.ms > 8 && slow.ms < all - 28, `${slow.ms} of ${all}`);
});

/** Comes after the test that replaces the clocks of the page. */
test('of a demo, only what frame() does is time of the processor, and input and loading are no time at all', async () => {
    // With a GPU that needs 40 ms for each frame.
    const { watchDemo } = await import('../page/demo.js');
    const now = () => performance.now();
    const work = (ms) => {
        for (const start = now(); now() - start < ms; );
    };
    let [done, most] = [0, 0];
    const fences = [];
    const gl = {
        SIGNALED: 1,
        fenceSync() {
            done = Math.max(done, now()) + 40;
            fences.push(done);
            return done;
        },
        flush() {},
        getSyncParameter: (fence) => (now() >= fence ? 1 : 0),
        isContextLost: () => false,
        deleteSync() {},
        getError: () => 0,
    };
    globalThis.location = { search: `?input=${encodeURIComponent('[{"step":5}]')}` };
    globalThis.document = { querySelector: () => ({ getContext: () => gl }), visibilityState: 'visible' };
    const errors = [];
    globalThis.demoWitness = { finish: async () => ({ errors, backends: ['webgl2'] }) };
    const calls = [];
    globalThis.demo = {
        ready: Promise.resolve(),
        prepare(step) {
            calls.push(step);
            work(step < 4 ? 60 : 6);
            return Promise.resolve();
        },
        frame() {
            most = Math.max(most, fences.filter((fence) => fence > now()).length);
            // Warming up takes longer.
            work(calls.length < 4 ? 15 : 1);
        },
        settled() {
            work(6);
            return Promise.resolve();
        },
    };
    const job = { metric: 'time', engine: 'rpixi', backend: 'webgl2', first: 4, last: 9 };
    turns = 0;
    const result = await watchDemo(job)();
    // One for `prepare` and two for the event, and three for `settled`.
    assert.equal(turns, 9 * (1 + 3) + 2);
    assert.deepEqual(calls, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
    assert.equal(most, 1);
    assert.equal(result.frames, 6);
    assert.equal(framesOf(result.cpuUs), 6);
    assert.ok(medianOf(result.cpuUs) >= 1000 && medianOf(result.cpuUs) < 2500, `${result.cpuUs}`);
    // All frames have to be finished, and what is subtracted is done while the GPU works.
    const text = JSON.stringify(result);
    assert.ok(result.waitedMs >= 12 && result.waitedMs < 30, text);
    assert.ok(result.frameMs + result.waitedMs >= 39.5 && result.frameMs + result.waitedMs < 60, text);
    errors.push('something is wrong');
    calls.length = 0;
    await assert.rejects(watchDemo(job)(), /something is wrong/);
});

test('times are counted by microseconds, from the shortest to the longest', () => {
    assert.deepEqual(countTimes([0.1, 0.0052, 0.1, 2, 0.0049]), [[5, 2], [100, 2], [2000, 1]]);
});
