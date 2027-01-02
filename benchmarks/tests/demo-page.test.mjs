// What page/demo.js does. Here, the clock only goes on when something takes time, so a busy machine changes nothing.

import assert from 'node:assert/strict';
import { test } from 'node:test';

let time = 0;
const events = [];
let isRunning = false;

/** Runs it so many milliseconds later, as a task of its own. */
function later(ms, run) {
    events.push({ at: time + ms, run });
    if (!isRunning) setImmediate(runNext);
    isRunning = true;
}

function runNext() {
    events.sort((a, b) => a.at - b.at);
    const { at, run } = events.shift();
    time = Math.max(time, at);
    run();
    isRunning = events.length > 0;
    if (isRunning) setImmediate(runNext);
}

const pause = (ms) => new Promise((resolve) => later(ms, resolve));
/** Keeps the processor busy. */
const work = (ms) => (time += ms);

class Channel {
    static all = [];
    posted = 0;
    /** How long a message takes. page/gpu.js would look at a fence thousands of times if it was as quick for it. */
    #ms = Channel.all.length === 0 ? 0.01 : 0.1;
    port1 = Object.assign(new EventTarget(), { start() {} });
    port2 = {
        postMessage: () => {
            this.posted++;
            later(this.#ms, () => this.port1.dispatchEvent(new Event('message')));
        },
    };

    constructor() {
        Channel.all.push(this);
    }
}

performance.now = () => time;
globalThis.MessageChannel = Channel;
globalThis.requestAnimationFrame = (callback) => later(16, () => callback(time));
const { setTimeout } = globalThis;
globalThis.setTimeout = (run, ms) => later(ms, run);
const { turn } = await import('../page/clock.js');
// Its turns are counted, but not how often page/gpu.js looks at a fence.
const [clock] = Channel.all;
const { Waiting, watchDemo, suspendGc } = await import('../page/demo.js');

test('a demo disables its renderer scheduler and checks the actual setting', () => {
    const gc = { enabled: true };
    const shell = { view: { renderer: { gc } } };
    assert.equal(suspendGc('pixi', {}, shell), false);
    assert.equal(gc.enabled, false);
    assert.throws(() => suspendGc('pixi', {}, { view: { renderer: {} } }), /no resource collector/);
    gc.enabled = true;
    assert.equal(suspendGc('rpixi', { suspendGc: () => false }, shell), false);
    assert.equal(gc.enabled, true);
    for (const value of [true, undefined]) {
        assert.throws(() => suspendGc('rpixi', { suspendGc: () => value }), /still enabled/);
    }
});
globalThis.setTimeout = setTimeout;

const isAbout = (value, expected) => Math.abs(value - expected) < 0.2;

test('both pages let other tasks run equally often, and the GPU only works for free if nothing has to be waited for', async () => {
    const ofPixi = async (count) => {
        for (let i = 0; i < count; i++) await turn();
    };
    const turnsOf = async (engine, ready) => {
        clock.posted = 0;
        await ready(new Waiting(engine, []));
        return clock.posted;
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
    later(1000, loaded.resolve);
    const slow = new Waiting('rpixi', [gpu]);
    const start = time;
    await slow.for(() => loaded.promise, 1);
    assert.ok(isAbout(slow.ms, 10) && isAbout(time - start, 40), `${slow.ms} of ${time - start}`);
});

/** A demo in a page with a GPU that needs 40 ms for each frame. Steps before the fourth take longer. */
function openDemo() {
    let done = 0;
    const [fences, underWay] = [[], []];
    const gl = {
        SIGNALED: 1,
        fenceSync() {
            done = Math.max(done, time) + 40;
            fences.push(done);
            return done;
        },
        flush() {},
        getSyncParameter: (fence) => (time >= fence ? 1 : 0),
        isContextLost: () => false,
        deleteSync() {},
        getError: () => 0,
    };
    globalThis.location = { search: `?input=${encodeURIComponent('[{"step":5}]')}` };
    globalThis.document = {
        querySelector: () => {
            throw new Error('the placeholder has no drawing context');
        },
        visibilityState: 'visible',
    };
    const errors = [];
    globalThis.demoWitness = { finish: async () => ({ errors, backends: ['webgl2'] }) };
    const calls = [];
    globalThis.demo = {
        canvas: { getContext: () => gl },
        suspendGc: () => false,
        ready: Promise.resolve(),
        prepare(step) {
            calls.push(step);
            work(step < 4 ? 60 : 6);
            return Promise.resolve();
        },
        frame() {
            const count = fences.filter((fence) => fence > time).length;
            underWay.push(count);
            // Warming up takes longer. Like browsers, this one waits while drawing if it still has another frame.
            work(calls.length < 4 ? 15 : count > 0 ? 4 : 1);
        },
        settled() {
            work(6);
            return Promise.resolve();
        },
    };
    return { underWay, errors, calls };
}

const JOB = { metric: 'time', engine: 'rpixi', backend: 'webgl2', first: 4, last: 15 };
const IN_PARTS = ['together', 'alone', 'together', 'alone', 'together', 'alone'];

test('of a demo, only what frame() does is time of the main thread, and input and loading are no time at all', async () => {
    const { underWay, errors, calls } = openDemo();
    const job = { ...JOB, paces: IN_PARTS };
    clock.posted = 0;
    const result = await watchDemo(job)();
    assert.equal(result.scheduledGc, false);
    // One for `prepare` and two for the event, and three for `settled`.
    assert.equal(clock.posted, 15 * (1 + 3) + 2);
    assert.deepEqual(calls, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]);
    // Every second part has one frame at a time.
    assert.deepEqual(underWay.slice(3), [0, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0]);
    assert.deepEqual([result.frames, result.alone.frames], [6, 6]);
    assert.deepEqual(result.cpuUs, [[1000, 6]]);
    assert.equal(result.heldMs, 2.5);
    const text = JSON.stringify(result);
    assert.ok(isAbout(result.waitedMs, 12), text);
    // All frames of a part have to be finished, and what is subtracted is done while the GPU works.
    assert.ok(isAbout(6 * (result.frameMs + result.waitedMs), 3 * (7 + 2 * 40)), text);
    // Each frame, and what `prepare` does for the first one of a part while the GPU has nothing to do.
    assert.ok(isAbout(result.alone.frameMs + result.waitedMs, 1 + 40 + 6 / 2), text);
    // The other loop waits for the GPU when a part ends, and not between two frames.
    assert.ok(result.alone.longestMs > 25 && result.longestMs < 10, text);
    errors.push('something is wrong');
    calls.length = 0;
    await assert.rejects(watchDemo(job)(), /something is wrong/);
});

test('a demo with few steps has one pace from the beginning to the end', async () => {
    const { underWay } = openDemo();
    const together = await watchDemo({ ...JOB, paces: ['together'] })();
    assert.deepEqual(underWay.slice(3), [0, ...Array(11).fill(1)]);
    assert.ok(together.frames === 12 && together.frameMs > 0 && together.cpuUs === undefined, JSON.stringify(together));
    openDemo();
    const alone = await watchDemo({ ...JOB, paces: ['alone'] })();
    assert.equal(alone.frameMs, undefined);
    assert.deepEqual([alone.alone.frames, alone.cpuUs], [12, [[1000, 12]]]);
});

test('the first steps of a part can be left out, and the clock starts when the GPU is done with them', async () => {
    const { underWay } = openDemo();
    const result = await watchDemo({ ...JOB, paces: ['together', 'alone'], skip: 2 })();
    assert.deepEqual(underWay.slice(3), [0, 1, 0, 1, 1, 1, 0, 0, 0, 0, 0, 0]);
    const text = JSON.stringify(result);
    assert.deepEqual([result.frames, result.alone.frames, result.cpuUs], [4, 4, [[1000, 4]]], text);
    assert.equal(result.heldMs, 4);
    // Only what these four frames take: the first one starts while the GPU has nothing to do.
    assert.ok(isAbout(4 * (result.frameMs + result.waitedMs), 7 + 4 * 40), text);
});
