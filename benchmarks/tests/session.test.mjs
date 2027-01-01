import assert from 'node:assert/strict';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';

import { SMOKE, Session, pausesOf, rotate } from '../driver/session.mjs';
import { Store } from '../driver/store.mjs';

const OPTIONS = { ...SMOKE, headless: true, chrome: 'test', pixi: 'test' };
const CASE = { id: 'sprites/moving/10', scene: 'sprites', variant: 'moving', count: 10, params: {} };
const GROUPS = ['P-GPU', 'P-GL', 'R-GPU', 'R-GL'];

function picture(value) {
    const pixels = new Uint8Array(400).fill(value);
    pixels[0] = 255 - value;
    return pixels;
}

/** Answers like the real one, and remembers what it was asked for. */
class FakeBench {
    jobs = [];
    pictures = {};
    frameMs = {};
    problems = [];

    async run(group, job) {
        this.jobs.push({ group, ...job });
        const problem = job.metric === 'time' && this.problems.shift();
        if (problem) throw new Error(problem);
        if (job.metric === 'picture') return { pixels: picture(this.pictures[group] ?? 50) };
        if (job.metric === 'draws') return { counts: [{ all: 1, stats: this.stats ?? 1 }] };
        const frameMs = this.frameMs[job.count]?.[group] ?? 1;
        return { frameMs, longestMs: this.longestMs ?? frameMs, cpuUs: [500], changeMs: 0.1 };
    }

    async close() {}

    times() {
        return this.jobs.filter((job) => job.metric === 'time').map(({ group, count }) => `${group} ${count}`);
    }
}

async function measure(bench, { options = OPTIONS, cases = [CASE], isStrict = false, file, metrics = ['time'] } = {}) {
    const directory = file ? undefined : mkdtempSync(join(tmpdir(), 'rpixi-session-'));
    const watcher = {
        conditions: async () => ({ load: 1 }),
        quiet: async () => {},
        since: async () => ({ mostOthers: 0, isBusy: false }),
    };
    const store = new Store(file ?? join(directory, 'runs.jsonl'));
    const session = new Session({ bench, store, watcher, options, isStrict, log: () => {} });
    // Builds are not needed to find out what is measured.
    session.fingerprintOf = async (group) => `build of ${group}`;
    try {
        await session.scenes(cases, GROUPS, metrics);
    } finally {
        if (directory) rmSync(directory, { recursive: true });
    }
    return { session, store };
}

test('a group that draws something else is not measured', async () => {
    const bench = new FakeBench();
    bench.pictures['R-GPU'] = 90;
    const { session, store } = await measure(bench);
    assert.deepEqual(bench.times().sort(), ['P-GL 10', 'P-GPU 10', 'R-GL 10']);
    assert.deepEqual(session.failures.map(({ group, metric }) => [group, metric]), [['R-GPU', 'picture']]);
    const run = store.runs.find(({ group, metric }) => group === 'R-GPU' && metric === 'picture');
    assert.match(run.result.problem, /pixels differ/);
});

test('draw calls that rpixi counts differently are reported', async () => {
    const bench = new FakeBench();
    bench.stats = 2;
    const { session } = await measure(bench, { metrics: ['draws'] });
    assert.match(session.failures[0].problem, /got 1 draw calls, but rpixi counts 2/);
});

test('what is done already is not measured again', async () => {
    const directory = mkdtempSync(join(tmpdir(), 'rpixi-session-'));
    try {
        const file = join(directory, 'runs.jsonl');
        const options = { ...OPTIONS, repetitions: 2 };
        const first = new FakeBench();
        // Stops in the middle, like somebody who needs the machine.
        const run = first.run.bind(first);
        first.run = (group, job) => {
            if (first.times().length === 5) throw Object.assign(new Error('stopped'), { isStop: true });
            return run(group, job);
        };
        const stopped = await measure(first, { file, options });
        assert.ok(stopped.session.failures.length > 0);
        const second = new FakeBench();
        const { session } = await measure(second, { file, options });
        assert.equal(session.failures.length, 0);
        assert.equal(first.times().length + second.times().length, GROUPS.length * 2);
        assert.equal(second.jobs.filter((job) => job.metric === 'picture').length, 0);
        const third = new FakeBench();
        await measure(third, { file, options });
        assert.equal(third.jobs.length, 0);
    } finally {
        rmSync(directory, { recursive: true });
    }
});

test('a measurement that fails is tried three times if it has to count', async () => {
    const bench = new FakeBench();
    bench.problems = ['crashed', 'crashed'];
    const { session, store } = await measure(bench, { isStrict: true, options: { ...OPTIONS, headless: true } });
    assert.equal(session.failures.length, 0);
    assert.equal(bench.times().length, GROUPS.length + 2);
    assert.equal(store.runs.filter((run) => run.problem === 'crashed').length, 2);
});

test('a pause that is there every time belongs to the result', async () => {
    const bench = new FakeBench();
    bench.longestMs = 900;
    const { session, store } = await measure(bench, { isStrict: true });
    assert.equal(session.failures.length, 0);
    const runs = store.runs.filter((run) => run.metric === 'time');
    assert.equal(runs.length, GROUPS.length * 3);
    assert.equal(runs.filter((run) => !run.problem).length, GROUPS.length);
});

test('more objects are only drawn until a frame takes longer than the display', async () => {
    const counts = [10, 20, 40];
    const cases = counts.map((count) => ({ ...CASE, id: `sprites/moving/${count}`, count, isBracket: count > 10 }));
    const bench = new FakeBench();
    bench.frameMs = { 10: { 'P-GPU': 20, 'P-GL': 5 }, 20: { 'P-GL': 30, 'R-GPU': 10 }, 40: {} };
    await measure(bench, { cases });
    const expected = ['P-GPU 10', 'P-GL 10', 'P-GL 20', 'R-GPU 10', 'R-GPU 20', 'R-GPU 40', 'R-GL 10', 'R-GL 20', 'R-GL 40'];
    assert.deepEqual(bench.times().sort(), expected.sort());
});

test('every repetition starts with another group', () => {
    const firsts = [0, 1, 2, 3].map((by) => rotate(GROUPS, by)[0]);
    assert.deepEqual(firsts, GROUPS);
    assert.deepEqual(rotate(GROUPS, 5), ['P-GL', 'R-GPU', 'R-GL', 'P-GPU']);
});

test('pauses are found', () => {
    const display = { hz: 60, longestMs: 17 };
    assert.deepEqual(pausesOf({ frameMs: 1, longestMs: 30, display: [display, display] }), []);
    assert.deepEqual(pausesOf({ frameMs: 50, longestMs: 900, display: [display] }), []);
    assert.equal(pausesOf({ frameMs: 1, longestMs: 300 }).length, 1);
    assert.equal(pausesOf({ frameMs: 1, display: [display, null] }).length, 1);
    assert.equal(pausesOf({ frameMs: 1, display: [{ hz: 120, longestMs: 9 }] }).length, 1);
    assert.equal(pausesOf({ frameMs: 1, display: [{ hz: 60, longestMs: 400 }] }).length, 1);
    assert.equal(pausesOf({ frameMs: 1, isVisible: false }).length, 1);
});
