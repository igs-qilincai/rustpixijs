import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';

import { usedBetween } from '../driver/measure.mjs';
import { Recorder, inTurn, pausesOf } from '../driver/recorder.mjs';
import { exportData } from '../driver/report.mjs';
import { SMOKE, Session, requireDefaultBuild, sourcesOf } from '../driver/session.mjs';
import { Store } from '../driver/store.mjs';

const OPTIONS = { ...SMOKE, headless: true, chrome: 'test', pixi: 'test' };
const CASE = { id: 'sprites/moving/10', scene: 'sprites', variant: 'moving', count: 10, params: {} };
const GROUPS = ['P-GPU', 'P-GL', 'R-GPU', 'R-GL'];

/** 100 by 10 pixels. */
function picture(value) {
    const pixels = new Uint8Array(4000).fill(value);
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
        if (job.metric === 'picture') {
            const pixels = picture(this.pictures[group] ?? 50);
            if (group === this.almost) pixels[1]++, (pixels[2] += 100);
            return { pixels };
        }
        if (job.metric === 'draws') return { counts: [{ all: 1, stats: this.stats ?? 1 }] };
        const frameMs = this.frameMs[job.count]?.[group] ?? 1;
        return { frameMs, longestMs: this.longestMs ?? frameMs, cpuUs: [[500, 1]], changeMs: 0.1 };
    }

    async close() {}

    times() {
        return this.jobs.filter((job) => job.metric === 'time').map(({ group, count }) => `${group} ${count}`);
    }
}

test('startup and size are only available with the default build', async () => {
    if (process.env.RPIXI_BENCH_SPINE !== '1') {
        assert.doesNotThrow(requireDefaultBuild);
        return;
    }
    const bench = new FakeBench();
    const session = new Session({ bench, options: OPTIONS });
    assert.throws(requireDefaultBuild, /default build/);
    await assert.rejects(session.start(GROUPS), /default build/);
    await assert.rejects(session.size(), /default build/);
    assert.deepEqual(bench.jobs, []);
});

/** A machine on which nothing else happens. */
const QUIET = {
    conditions: async () => ({ load: 1 }),
    quiet: async () => {},
    since: async () => ({ cpu: { mean: 0, most: 0, isBusy: false }, gpu: undefined }),
};

async function measure(bench, { options = OPTIONS, cases = [CASE], file, metrics = ['time'], watcher = QUIET, groups = GROUPS, ...rest } = {}) {
    const directory = file ? undefined : mkdtempSync(join(tmpdir(), 'rpixi-session-'));
    const store = new Store(file ?? join(directory, 'runs.jsonl'));
    const session = new Session({ bench, store, watcher, options, isStrict: false, log: () => {}, ...rest });
    // Builds are not needed to find out what is measured.
    session.fingerprintOf = async () => 'build';
    try {
        await session.scenes(cases, groups, metrics);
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

test('a scene decides how many pixels may differ', async () => {
    const bench = new FakeBench();
    bench.almost = 'R-GL';
    assert.deepEqual((await measure(bench)).session.failures, []);
    const { session } = await measure(bench, { cases: [{ ...CASE, maxShare: 0 }] });
    assert.deepEqual(session.failures.map(({ group }) => group), ['R-GL']);
});

test('a scene with texts compares what they say', async () => {
    const bench = new FakeBench();
    bench.pictures['R-GPU'] = 90;
    const block = { text: 'a', size: 20, lines: 1, width: 10, height: 10 };
    bench.blocks = { 'R-GL': [{ ...block, lines: 2 }] };
    const run = bench.run.bind(bench);
    bench.run = async (group, job) => ({ ...(await run(group, job)), blocks: bench.blocks[group] ?? [block] });
    const { session } = await measure(bench, { cases: [{ ...CASE, compares: 'text' }] });
    assert.deepEqual(session.failures.map(({ group, problem }) => [group, problem]), [['R-GL', 'the lines of text 0 differs']]);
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

test('pictures that were refused are compared again the next time', async () => {
    const directory = mkdtempSync(join(tmpdir(), 'rpixi-session-'));
    try {
        const file = join(directory, 'runs.jsonl');
        const bench = new FakeBench();
        const run = bench.run.bind(bench);
        bench.run = async (group, job) => {
            if (group === 'R-GPU' && job.metric === 'picture') throw new Error('the page crashed');
            return run(group, job);
        };
        const first = await measure(bench, { file });
        assert.deepEqual(first.session.failures.map(({ group }) => group), ['R-GPU']);
        bench.run = run;
        const { session, store } = await measure(bench, { file });
        assert.deepEqual(session.failures, []);
        const fingerprints = new Map([[CASE.id, 'build']]);
        const { runs } = exportData({ runs: store.runs, fingerprints });
        assert.ok(runs.every(({ result }) => !result.problem));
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

test('errors are kept without what tells whose machine it is', async () => {
    const bench = new FakeBench();
    bench.problems = [`no file ${homedir()}/a`];
    const { session } = await measure(bench);
    assert.deepEqual(session.failures.map(({ problem }) => problem), ['no file …/a']);
});

test('a pause that is there every time belongs to the result', async () => {
    const bench = new FakeBench();
    bench.longestMs = 900;
    const { session, store } = await measure(bench, { isStrict: true });
    assert.equal(session.failures.length, 0);
    const runs = store.runs.filter((run) => run.metric === 'time');
    assert.equal(runs.length, GROUPS.length * 3);
    const counted = runs.filter((run) => !run.problem);
    assert.equal(counted.length, GROUPS.length);
    assert.ok(counted.every((run) => run.attempt === 3 && run.pause));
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

test('all repetitions decide together whether more objects are needed', async () => {
    const cases = [10, 20].map((count) => ({ ...CASE, id: `sprites/moving/${count}`, count, isBracket: count > 10 }));
    const bench = new FakeBench();
    const times = [16, 16, 17, 16, 17];
    const run = bench.run.bind(bench);
    bench.run = async (group, job) => {
        const result = await run(group, job);
        if (job.metric !== 'time' || job.count !== 10) return result;
        return { ...result, frameMs: group === 'P-GL' ? 17 : times[bench.times().length % 5] };
    };
    await measure(bench, { cases, options: { ...OPTIONS, repetitions: 5 } });
    const more = Map.groupBy(bench.times().filter((name) => name.endsWith(' 20')), (name) => name.split(' ')[0]);
    assert.equal(more.get('P-GL'), undefined);
    assert.ok(more.size > 0);
    for (const [group, list] of more) assert.equal(list.length, 5, group);
});

test('every repetition starts with another group, and none always comes after the same one', () => {
    const all = [...GROUPS, 'R-N'];
    for (const list of [all, GROUPS, ['P-GPU', 'R-GPU'], ['R-GL'], []]) {
        const orders = [1, 2, 3, 4, 5].map((repetition) => inTurn(list, 0, repetition));
        for (const order of orders) assert.deepEqual(order.toSorted(), list.toSorted());
        assert.equal(new Set(orders.map(([first]) => first)).size, list.length || 1);
    }
    const before = (repetition) => {
        const order = inTurn(all, 0, repetition);
        return order[(order.indexOf('R-GPU') + 4) % 5];
    };
    assert.equal(new Set([1, 2, 3, 4].map(before)).size, 4);
});

test('the groups of a session take turns', async () => {
    const bench = new FakeBench();
    await measure(bench, { options: { ...OPTIONS, repetitions: 4 } });
    assert.equal(new Set([0, 4, 8, 12].map((i) => bench.times()[i])).size, 4);
});

test('what the calibration has found wrong is not measured', async () => {
    const bench = new FakeBench();
    const problemOf = (metric, group) => (metric === 'time' && group === 'R-GL' ? 'the calibration has failed' : undefined);
    const { session } = await measure(bench, { problemOf });
    assert.deepEqual(bench.times().sort(), ['P-GL 10', 'P-GPU 10', 'R-GPU 10']);
    assert.deepEqual(session.failures.map(({ group, metric }) => [group, metric]), [['R-GL', 'time']]);
});

test('if the calibration is wrong about what the processes use, only that is not measured, and the run says why', async () => {
    const bench = new FakeBench();
    const problemOf = (metric, group) => (metric === 'processes' && ['P-GL', 'R-N'].includes(group) ? 'the calibration has failed' : undefined);
    const { session, store } = await measure(bench, { problemOf, groups: [...GROUPS, 'R-N'] });
    assert.deepEqual(bench.times().sort(), ['P-GL 10', 'P-GPU 10', 'R-GL 10', 'R-GPU 10', 'R-N 10']);
    assert.deepEqual(session.failures.map(({ group, metric }) => [group, metric]), [['P-GL', 'processes']]);
    for (const { group, metric, processes } of bench.jobs) {
        if (metric === 'time') assert.equal(processes, group === 'P-GL' ? undefined : OPTIONS.processes, group);
    }
    for (const { group, metric, result } of store.runs) {
        if (metric === 'time') assert.equal(result.usedProblem, group === 'P-GL' ? 'the calibration has failed' : undefined, group);
    }
});

test('resuming after calibration keeps the reason why an earlier run lacks process data', async () => {
    const directory = mkdtempSync(join(tmpdir(), 'rpixi-session-'));
    try {
        const file = join(directory, 'runs.jsonl');
        const groups = ['P-GL'];
        const problemOf = (metric) => (metric === 'processes' ? 'calibration failed' : undefined);
        await measure(new FakeBench(), { file, groups, problemOf });
        const next = new FakeBench();
        const { session, store } = await measure(next, { file, groups });
        assert.deepEqual(session.failures, []);
        assert.deepEqual(next.times(), []);
        const times = store.runs.filter((run) => run.metric === 'time');
        assert.deepEqual(times.map(({ result }) => result.usedProblem), ['calibration failed']);
    } finally {
        rmSync(directory, { recursive: true });
    }
});

test('what the processes used is the difference, and the page is the renderer that used most', () => {
    const processes = (renderer, other, gpu) => [
        { type: 'browser', id: 1, cpuTime: 9 + renderer },
        { type: 'renderer', id: 2, cpuTime: renderer },
        { type: 'renderer', id: 3, cpuTime: other },
        { type: 'GPU', id: 4, cpuTime: gpu },
    ];
    const { page, gpu } = usedBetween(processes(1, 50, 4), [...processes(1.5, 50.1, 4.25), { type: 'renderer', id: 5, cpuTime: 7 }]);
    assert.ok(Math.abs(page - 500) < 1e-6 && Math.abs(gpu - 250) < 1e-6, `${page}, ${gpu}`);
    const another = processes(1, 50, 4).map((one) => (one.type === 'GPU' ? { ...one, id: 6 } : one));
    assert.throws(() => usedBetween(processes(1, 50, 4), another), /another process now, GPU/);
});

const BUSY = { others: { cpu: { isBusy: true, most: 400 } } };

/** One measurement with a machine that says these things after each attempt. */
async function attempt(afterwards, result = { frameMs: 1, longestMs: 1, cpuUs: [[500, 1]] }) {
    const directory = mkdtempSync(join(tmpdir(), 'rpixi-recorder-'));
    const store = new Store(join(directory, 'runs.jsonl'));
    let [attempts, isOver] = [0, false];
    const now = () => (isOver && afterwards[attempts - 1]) || {};
    const watcher = {
        quiet: async () => (isOver = false),
        conditions: async () => ({ thermal: 'nominal', ...now().conditions }),
        since: async () => ({ cpu: { isBusy: false }, gpu: { isBusy: false }, ...now().others }),
    };
    const recorder = new Recorder({ store, watcher, options: { headless: true }, isStrict: true, log: () => {} });
    const start = async () => {
        attempts++;
        isOver = true;
        return result;
    };
    const run = { id: 'some/case/1', group: 'R-GPU', metric: 'time', repetition: 1, fingerprint: 'build' };
    try {
        return { done: await recorder.measure(run, start, { isTimed: true }), store, recorder, attempts: () => attempts };
    } finally {
        rmSync(directory, { recursive: true });
    }
}

test('times do not count while other programs are busy or the machine is hot', async () => {
    const hot = { conditions: { thermal: 'serious' } };
    const { done, store, attempts } = await attempt([BUSY, hot]);
    assert.equal(attempts(), 3);
    assert.equal(done.attempt, 3);
    assert.deepEqual(store.runs.map(({ problem }) => problem), ['other programs were busy', 'the machine is hot (serious)', undefined]);
    const drawing = await attempt([{ others: { gpu: { isBusy: true, most: 30 } } }]);
    assert.deepEqual(drawing.store.runs.map(({ problem }) => problem), ['other programs used the GPU', undefined]);
});

test('the third attempt only counts if nothing but a long frame was wrong', async () => {
    const never = await attempt([BUSY, BUSY, BUSY]);
    assert.equal(never.done, undefined);
    assert.equal(never.recorder.failures.length, 1);
    const slow = { frameMs: 1, longestMs: 500, cpuUs: [[500, 1]] };
    assert.ok((await attempt([], slow)).done.pause);
    // Also if there is one in both loops.
    const both = await attempt([], { ...slow, alone: { frameMs: 1, longestMs: 400 } });
    assert.equal(both.done.pause, 'a frame took 500 ms; a frame took 400 ms');
    assert.equal((await attempt([{}, {}, BUSY], slow)).done, undefined);
});

test('what runs in the page decides whether something is measured again', () => {
    const files = sourcesOf('hit-test').map((file) => file.split('/').slice(-2).join('/'));
    for (const name of ['page/main.js', 'page/measure.js', 'page/gpu.js', 'page/index.html', 'hit-test/pixi.js', 'hit-test/input.js']) {
        assert.ok(files.includes(name), name);
    }
    assert.ok(files.includes('driver/chrome.mjs') && files.includes('dist/pixi.min.mjs'));
});

test('so does a plugin that the page imports', () => {
    const npm = mkdtempSync(join(tmpdir(), 'rpixi-npm-'));
    try {
        for (const name of ['@some/plugin/dist', 'other']) {
            mkdirSync(join(npm, name), { recursive: true });
            for (const file of ['index.js', 'part.mjs', 'README.md']) writeFileSync(join(npm, name, file), '');
        }
        const filesWith = (imports) => {
            const html = `<script type="importmap">${JSON.stringify({ imports: { 'pixi.js': '/pixi/pixi.min.mjs', ...imports } })}</script>`;
            return sourcesOf('spine', { html, npm }).filter((file) => file.startsWith(npm)).map((file) => file.slice(npm.length + 1));
        };
        assert.deepEqual(filesWith({}), []);
        const both = { '@some/plugin': '/npm/@some/plugin/dist/index.js', '@some/plugin/': '/npm/@some/plugin/' };
        assert.deepEqual(filesWith(both), ['@some/plugin/dist/index.js', '@some/plugin/dist/part.mjs']);
    } finally {
        rmSync(npm, { recursive: true });
    }
});

test('only the Spine scene reads and fingerprints the optional runtime', () => {
    const npm = mkdtempSync(join(tmpdir(), 'rpixi-npm-'));
    try {
        const runtime = join(npm, '@esotericsoftware/spine-pixi-v8/dist/esm/spine-pixi-v8.min.mjs');
        const pluginFiles = (scene) => sourcesOf(scene, { npm }).filter((file) => file.startsWith(npm));
        assert.deepEqual(pluginFiles('sprites'), []);
        assert.throws(() => pluginFiles('spine'), /spine-pixi-v8/);
        mkdirSync(join(npm, '@esotericsoftware/spine-pixi-v8/dist/esm'), { recursive: true });
        writeFileSync(runtime, 'export {}');
        assert.deepEqual(pluginFiles('spine'), [runtime]);
        assert.deepEqual(pluginFiles('sprites'), []);
    } finally {
        rmSync(npm, { recursive: true });
    }
});

test('pauses are found', () => {
    const display = { hz: 60, longestMs: 17 };
    assert.deepEqual(pausesOf({ frameMs: 1, longestMs: 30, display: [display, display] }), []);
    assert.deepEqual(pausesOf({ frameMs: 50, longestMs: 900, display: [display] }), []);
    assert.equal(pausesOf({ frameMs: 1, longestMs: 101 }).length, 1);
    // Each loop is compared with its own mean.
    const loops = (longestMs, longestAlone) => ({ frameMs: 10, longestMs, alone: { frameMs: 20, longestMs: longestAlone } });
    assert.deepEqual(pausesOf(loops(190, 390)), []);
    assert.deepEqual(pausesOf(loops(390, 190)), ['a frame took 390 ms']);
    assert.deepEqual(pausesOf(loops(190, 410)), ['a frame took 410 ms']);
    assert.equal(pausesOf({ frameMs: 1, display: [display, null] }).length, 1);
    assert.equal(pausesOf({ frameMs: 1, display: [{ hz: 120, longestMs: 9 }] }).length, 1);
    assert.equal(pausesOf({ frameMs: 1, display: [{ hz: 60, longestMs: 400 }] }).length, 1);
    assert.equal(pausesOf({ frameMs: 1, isVisible: false }).length, 1);
});
