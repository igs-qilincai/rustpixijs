// What the page does, with a GPU, a context and classes of WebGPU that are not real.

import assert from 'node:assert/strict';
import { test } from 'node:test';

import { medianOf } from '../driver/stats.mjs';
import { countDraws } from '../page/draws.js';
import { Gpu, awake, nap } from '../page/gpu.js';
import { timePasses, timesOfFrames } from '../page/gpu-time.js';
import { Measurement, PACES, countTimes, describeLoops } from '../page/measure.js';
import { numberOf } from '../page/random.js';

const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const busy = (ms) => {
    for (const start = performance.now(); performance.now() - start < ms; );
};

/**
 * Needs `gpuMs` for each frame, one after the other, and remembers how many were waiting when each one started. Like
 * browsers, it makes the page wait `blockedMs` while drawing if there are others.
 */
function pretend({ gpuMs = 2, changeMs = 0, blockedMs = 0 } = {}) {
    let [waiting, last] = [0, Promise.resolve()];
    const seen = { waiting: [], steps: [], rests: [], drawn: 0, done: 0 };
    const bench = {
        change(step) {
            seen.waiting.push(waiting);
            seen.steps.push(step);
            busy(changeMs);
        },
        draw() {
            seen.drawn++;
            if (waiting > 0) busy(blockedMs);
        },
    };
    const finished = (rest) => {
        seen.rests.push(rest);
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
const ONCE = { alone: { frames: 1 }, warmUp: NO_WARM_UP };

test('a frame starts when less than two are with the GPU, and the time includes all of them', async () => {
    const { seen, measurement } = pretend({ gpuMs: 5 });
    const { frames, frameMs } = await measurement.time({ ...ONCE, frames: 20 });
    assert.deepEqual(seen.waiting, [0, ...Array(19).fill(1), 0]);
    assert.equal(seen.done, 21);
    assert.equal(frames, 20);
    assert.ok(frameMs >= 5, `${frameMs}`);
});

test('Spine drawing uses paired main-thread samples from isolated frames before rounding', async () => {
    const measure = async (scene) => {
        const samples = [[1, 11], [8, 9], [9, 18]];
        const measurement = new Measurement();
        measurement.frame = async (pace) => pace === PACES.alone ? samples.shift() : [20, 21];
        return measurement.time({ ...ONCE, scene, frames: 1, alone: { frames: 3 } });
    };
    const { changeMs, drawMs, cpuUs } = await measure('spine');
    assert.equal(changeMs, 8);
    assert.equal(medianOf(cpuUs) / 1000 - changeMs, 3);
    assert.equal(drawMs, 9);
    assert.equal((await measure('sprites')).drawMs, undefined);
});

test('changes and drawing belong to the time of the main thread, and waiting does not', async () => {
    const { seen, measurement } = pretend({ gpuMs: 10, changeMs: 2, blockedMs: 20 });
    const result = await measurement.time({ ...ONCE, frames: 4, alone: { frames: 10 } });
    const { changeMs, cpuUs, heldMs } = result;
    assert.ok(changeMs >= 2 && changeMs < 5, `${changeMs}`);
    assert.ok(cpuUs.every(([time]) => time >= 2000) && medianOf(cpuUs) < 8000, `${cpuUs}`);
    // With another frame, nobody can tell them apart.
    assert.ok(heldMs >= 22, `${heldMs}`);
    assert.equal(framesOf(cpuUs), 10);
    // The wait for the GPU is between these frames, and longer than between the others.
    const { frames, frameMs, longestMs } = result.alone;
    assert.ok(frames === 10 && frameMs >= 12 && longestMs >= 12, `${frameMs}, ${longestMs}`);
    assert.deepEqual(seen.waiting, [0, 1, 1, 1, ...Array(10).fill(0)]);
    assert.equal(seen.drawn, 14);
    assert.deepEqual(seen.steps, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]);
});

test('the thread does not sleep while it waits for a single frame', async () => {
    const { measurement } = pretend({ gpuMs: 50 });
    const before = performance.eventLoopUtilization();
    await measurement.frame();
    await measurement.frame(PACES.alone);
    const { utilization } = performance.eventLoopUtilization(before);
    assert.ok(utilization > 0.8, `${utilization}`);
    await measurement.finish();
});

test('the frames for the processes overlap as well, and the thread may sleep', async () => {
    const { seen, measurement } = pretend({ gpuMs: 20 });
    const before = performance.eventLoopUtilization();
    const { frames, frameMs } = await measurement.relaxed({ frames: 5, minMs: 0 });
    const { utilization } = performance.eventLoopUtilization(before);
    assert.ok(utilization < 0.5, `${utilization}`);
    assert.deepEqual(seen.waiting, [0, 1, 1, 1, 1]);
    assert.ok(seen.rests.every((rest) => rest === nap));
    assert.equal(frames, 5);
    assert.ok(frameMs >= 20 && seen.done === 5, `${frameMs}`);
    assert.ok((await measurement.relaxed({ frames: 1, minMs: 90 })).frames > 1);
});

test('a loop that there was not is missing, and not zero', () => {
    const loop = { times: [1, 3], ms: 10, longestMs: 7 };
    assert.deepEqual(describeLoops({ together: loop }), { frames: 2, frameMs: 5, longestMs: 7, heldMs: 2 });
    assert.deepEqual(describeLoops({ alone: loop }), { cpuUs: [[1000, 1], [3000, 1]], alone: { frames: 2, frameMs: 5, longestMs: 7 } });
});

test('what the GPU reports as an error ends the waiting', async () => {
    await assert.rejects(awake(pause(5).then(() => Promise.reject(new Error('lost')))), /lost/);
    assert.equal(await awake(Promise.resolve(3)), 3);
});

test('short frames are measured for long enough', async () => {
    const { measurement } = pretend({ gpuMs: 0 });
    const start = performance.now();
    const { frames, cpuUs, frameMs } = await measurement.time({ ...ONCE, frames: 2, minMs: 100, alone: { frames: 2, minMs: 50 } });
    assert.ok(performance.now() - start >= 150);
    assert.ok(framesOf(cpuUs) > 2);
    assert.ok(frames > 2 && frameMs * frames >= 99);
});

test('warming up takes as long as it says', async () => {
    const warmUp = { minMs: 60, maxMs: 1000, segment: 3, tolerance: 10 };
    const steady = await pretend({ changeMs: 1 }).measurement.time({ ...ONCE, frames: 1, warmUp });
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
    // Or asking would be most of what the process of the page does.
    const end = performance.now() + 50;
    asked = 0;
    gl.getSyncParameter = () => (asked++, performance.now() > end ? 1 : 0);
    await new Gpu({ getContext: () => gl }, 'webgl2').finished(nap);
    assert.ok(asked > 3 && asked <= 52, `${asked}`);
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
    // Before there are more sets than a device can have.
    assert.equal(passes.isFull(), false);
    for (let i = 2049; i < 32_768; i++) draw();
    assert.equal(passes.isFull(), true);
    assert.equal(sets, 16);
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

test('passes can run before others recorded earlier, with or without overlap', () => {
    const passes = [
        { frame: 0, begin: 4_000_000n, end: 8_000_000n },
        { frame: 0, begin: 0n, end: 2_000_000n },
        { frame: 1, begin: 12_000_000n, end: 16_000_000n },
        { frame: 1, begin: 9_000_000n, end: 14_000_000n },
        { frame: 1, begin: 10_000_000n, end: 12_000_000n },
        { frame: 2, begin: 18_000_000n, end: 19_000_000n },
        { frame: 2, begin: 15_000_000n, end: 17_000_000n },
    ];
    assert.deepEqual(timesOfFrames(passes, 3), [6, 7, 2]);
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

test('times are counted by microseconds, from the shortest to the longest', () => {
    assert.deepEqual(countTimes([0.1, 0.0052, 0.1, 2, 0.0049]), [[5, 2], [100, 2], [2000, 1]]);
});

test('no label shows a number that was there a short time ago, or one with more digits', () => {
    for (const count of [10, 1000, 10_000]) {
        const seen = new Set();
        for (let step = 1; seen.size < 90_000; step++) {
            for (let index = 0; index < count; index++) seen.add(numberOf(step, index, count));
            assert.equal(seen.size, step * count);
        }
        assert.ok([...seen].every((number) => `${number}`.length === 5));
    }
});
