import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';

import { renderDemos } from '../driver/demo-report.mjs';
import {
    DemoSession,
    FULL_DEMOS,
    SMOKE_DEMOS,
    canRun,
    demoFingerprint,
    filesOfDemo,
    isClose,
    joinResults,
    stepsOf,
    timedJobsOf,
} from '../driver/demos.mjs';
import { exportData } from '../driver/report.mjs';
import { Store } from '../driver/store.mjs';

const CELLS = { p_gpu: 'run', p_gl: 'run', r_gpu: 'full', r_gl: 'full', r_n: 'full' };
const demoOf = (id, more = {}) => ({ id, group: 'objects', features: ['M4: Text'], enlarge: 'copies', input: [], ...CELLS, ...more });
const ALL = ['P-GPU', 'P-GL', 'R-GPU', 'R-GL', 'R-N'];
const OPTIONS = { ...FULL_DEMOS, headless: false, chrome: 'Chrome/1', pixi: '8.24.0' };
const WATCHER = { conditions: async () => ({}), quiet: async () => {}, since: async () => ({ isBusy: false }) };

const resultOf = (frameMs, cpuMs = frameMs / 4) => ({ frameMs, longestMs: frameMs, cpuUs: [[cpuMs * 1000, 300]] });

/** Answers like the real one, and remembers what it was asked for. */
class FakeBench {
    jobs = [];
    differs = [];
    cannotRun = [];
    timeOf = () => 5;

    async run(group, { demo, copies, metric, ...job }) {
        this.jobs.push({ group, id: demo.id, copies, metric, ...job });
        if (metric === 'draws') return group === 'R-N' ? { stats: [3] } : { counts: [{ all: 3 }] };
        const { cpuUs, ...rest } = resultOf(this.timeOf(group, copies, this.jobs.length, job));
        const { paces } = job;
        return { ...(paces.includes('together') && rest), ...(paces.includes('alone') && { cpuUs }) };
    }

    async compare(demo, groups) {
        this.jobs.push({ id: demo.id, metric: 'picture', groups });
        return Object.fromEntries(groups.map((group) => [group, this.differs.includes(group) ? { problem: 'differs' } : {}]));
    }

    async findCopies(demo, start) {
        this.jobs.push({ id: demo.id, metric: 'copies', start });
        if (!this.cannotRun.includes(start)) return { copies: start, failed: [] };
        return { copies: start / 4, failed: [{ copies: start, cell: 'p_gl', reason: 'too many' }] };
    }

    times(copies) {
        return this.jobs.filter((job) => job.metric === 'time' && job.copies === copies).map(({ group }) => group);
    }
}

async function withSession(bench, use, { options = OPTIONS, ported = ['a', 'b'], ...more } = {}) {
    const directory = mkdtempSync(join(tmpdir(), 'rpixi-demos-'));
    const open = () => {
        const store = new Store(join(directory, 'demos.jsonl'));
        const session = new DemoSession({ bench, store, watcher: WATCHER, options, isStrict: false, ported, log: () => {}, ...more });
        session.fingerprintOf = async (demo, { onlyPixi } = {}) => (onlyPixi ? 'pixi' : 'build');
        return { session, store };
    };
    try {
        return await use(open(), open);
    } finally {
        rmSync(directory, { recursive: true });
    }
}

test('the steps are those of PLAN.md, unless the demo says otherwise', () => {
    assert.deepEqual(stepsOf({}), [301, 600]);
    assert.deepEqual(stepsOf({ measure: [31, 130] }), [31, 130]);
    assert.deepEqual(stepsOf({}, SMOKE_DEMOS), [31, 60]);
    assert.deepEqual(stepsOf({ measure: [11, 40] }, SMOKE_DEMOS), [11, 40]);
    // Nothing happens any more in a demo that has an end of its own.
    assert.deepEqual([{}, { measure: [151, 450] }].map((demo) => stepsOf(demo, { until: 900 })), [[301, 900], [151, 450]]);
});

test('both times take turns in six parts, or a demo with few steps runs once for each', () => {
    const [job, ...others] = timedJobsOf({}, FULL_DEMOS);
    assert.deepEqual([job, others], [{ steps: [301, 600], paces: ['together', 'alone', 'together', 'alone', 'together', 'alone'], skip: 0 }, []]);
    assert.equal(timedJobsOf({ measure: [151, 450] }, FULL_DEMOS).length, 1);
    const both = ['together', 'alone'].map((pace) => ({ steps: [31, 130], paces: [pace], skip: 0 }));
    assert.deepEqual(timedJobsOf({ measure: [31, 130] }, { ...FULL_DEMOS, skip: 10 }), both);
    // A trial with less steps is like the real one.
    assert.equal(timedJobsOf({}, SMOKE_DEMOS).length, 1);
    assert.equal(timedJobsOf({ measure: [31, 130] }, SMOKE_DEMOS).length, 2);
    const longer = { ...FULL_DEMOS, until: 900, skip: 10 };
    assert.deepEqual(timedJobsOf({}, longer).map(({ steps, skip }) => [steps, skip]), [[[301, 900], 10]]);
    assert.throws(() => timedJobsOf({}, { ...FULL_DEMOS, skip: 50 }), /only has 50 steps/);
});

test('a result out of two runs has what was noticed in either of them', () => {
    const [first, second] = [
        { frameMs: 1, waitedMs: 3, display: ['a', 'b'], isVisible: true },
        { cpuUs: [[1, 2]], waitedMs: 4, display: ['c', 'd'], isVisible: false, messages: ['late'] },
    ];
    const both = { frameMs: 1, waitedMs: 3, cpuUs: [[1, 2]], display: ['a', 'b', 'c', 'd'], isVisible: false, messages: ['late'] };
    assert.deepEqual(joinResults([first, second]), both);
    assert.deepEqual(joinResults([first]), first);
    assert.deepEqual(joinResults([{ frameMs: 1 }, { cpuUs: [] }]), { frameMs: 1, cpuUs: [] });
});

test('the report checks the resource scheduler in both parts of short demos', () => {
    const off = { scheduledGc: false };
    const report = (parts) => reportOf([demoOf('a', { copies: 1 })], {}, {
        more: [{ id: 'a/1', group: 'P-GL', metric: 'time', result: { ...resultOf(1), ...joinResults(parts) } }],
    });
    assert.match(report([off, off]), /Scheduled resource collection was off in every measured renderer/);
    for (const other of [{}, { scheduledGc: true }]) {
        for (const parts of [[off, other], [other, off]]) {
            assert.match(report(parts), /not confirmed off in 1 of 1 runs/);
        }
    }
});

test('a demo with few steps is measured twice for each result', async () => {
    const bench = new FakeBench();
    await withSession(bench, async ({ session, store }) => {
        await session.demos([demoOf('a', { copies: 1, measure: [31, 130] })], ['P-GL']);
        const paces = bench.jobs.filter(({ metric }) => metric === 'time').map(({ paces }) => paces.join());
        assert.deepEqual(paces, ['together', 'alone', 'together', 'alone', 'together', 'alone']);
        const results = store.runs.filter(({ metric }) => metric === 'time').map(({ result }) => result);
        assert.equal(results.length, 3);
        assert.ok(results.every(({ frameMs, cpuUs }) => frameMs === 5 && cpuUs[0][0] === 1250));
    });
});

test('a trial tells how much longer a frame takes in parts than in a row', async () => {
    const bench = new FakeBench();
    bench.timeOf = (group, copies, i, { paces }) => (paces.length > 1 ? { 'P-GL': 5.2, 'R-GL': 5.1 }[group] : 5);
    const demos = [demoOf('a', { copies: 16 }), demoOf('b', { measure: [31, 130] })];
    await withSession(bench, async ({ session }) => {
        const found = await session.compareParts(demos, ['P-GL', 'R-GL']);
        assert.deepEqual(found.map(({ id, group, isApart }) => [id, group, isApart]), [['a/16', 'P-GL', true], ['a/16', 'R-GL', false]]);
        assert.ok(Math.abs(found[0].more - 0.04) < 1e-9);
        assert.deepEqual([found[0].parts.median, found[0].row.median, found[0].row.count], [5.2, 5, 3]);
        assert.equal(bench.jobs.length, 2 * 2 * 3);
        // Or one of them would always come after the other.
        const orders = [0, 2, 4, 6, 8, 10].map((i) => bench.jobs[i].paces.length > 1);
        assert.equal(new Set(orders).size, 2);
        const skips = bench.jobs.map(({ paces, skip, steps }) => `${paces.length} ${skip} ${steps}`);
        assert.deepEqual([...new Set(skips)].sort(), ['1 0 301,600', '6 10 301,600']);
    }, { options: { ...OPTIONS, skip: 10 } });
});

test('a demo runs where demos.toml and the build allow it', () => {
    const demo = demoOf('a', { p_gpu: 'unsupported', r_n: 'n/a', r_gl: 'adapted' });
    assert.deepEqual(ALL.filter((group) => canRun(demo, group, ['a'])), ['P-GL', 'R-GPU', 'R-GL']);
    assert.deepEqual(ALL.filter((group) => canRun(demo, group, [])), ['P-GL']);
});

test('results are close if they overlap or are apart by 5 to 15 %', () => {
    const lists = (time, cpu = [1, 9]) => [[time[0], cpu[0]], [time[1], cpu[1]]].map(([t, c]) => [0, 1, 2].map((i) => resultOf(t + i / 1000, c)));
    assert.equal(isClose(...lists([5, 10])), false);
    assert.equal(isClose(...lists([5, 5.5])), true);
    assert.equal(isClose(...lists([5, 5.9])), false);
    assert.equal(isClose(...lists([5, 5.1])), false);
    assert.equal(isClose(...lists([5, 5])), true);
    assert.equal(isClose(...lists([5, 10], [1, 1.1])), true);
    // The clock cannot tell these apart, so more of them would not help.
    assert.equal(isClose(...lists([5, 10], [0.1, 0.11])), false);
});

test('extra demo measurements include both percentage limits and exclude CPU gaps of 20 µs', () => {
    const needsMore = (left, right) => {
        const runs = (ms, cpu) => Array.from({ length: 3 }, () => resultOf(ms, cpu));
        return isClose(runs(5, left), runs(10, right));
    };
    assert.equal(needsMore(0.35, 0.37), false);
    assert.equal(needsMore(0.371, 0.35), true);
    assert.equal(needsMore(0.8, 0.839), false);
    assert.equal(needsMore(0.8, 0.84), true);
    assert.equal(needsMore(0.7, 0.805), true);
    assert.equal(needsMore(0.7, 0.806), false);
    // The clock rule does not apply to the mean of many frames.
    assert.equal(isClose([resultOf(0.35, 1)], [resultOf(0.37, 2)]), true);
});

test('everything is measured three times, and only close comparisons of enlarged demos more often', async () => {
    const bench = new FakeBench();
    // Both pairs are close with one copy, but that decides nothing.
    bench.timeOf = (group, copies, i) => ({ 'R-GPU': copies === 1 ? 5 : 20, 'R-GL': 5.5 })[group] ?? 5 + i / 1e5;
    await withSession(bench, async ({ session, store }, open) => {
        await session.demos([demoOf('a', { copies: 16 })], ALL);
        assert.deepEqual(session.failures, []);
        assert.equal(bench.times(1).length, 3 * 5);
        const counts = Map.groupBy(bench.times(16), (group) => group);
        for (const group of ALL) assert.equal(counts.get(group).length, ['P-GL', 'R-GL'].includes(group) ? 8 : 3, group);
        assert.equal(bench.jobs.filter((job) => job.metric === 'draws').length, 2 * 5);
        assert.ok(bench.jobs.filter((job) => job.steps).every(({ steps }) => steps[0] === 301 && steps[1] === 600));

        const before = bench.jobs.length;
        await open().session.demos([demoOf('a', { copies: 16 })], ALL);
        assert.equal(bench.jobs.length, before);
        assert.ok(store.runs.length > 0);
    });
});

test('a calibration that gets too old is repeated before the next demo', async () => {
    const bench = new FakeBench();
    let [asked, problem] = [0, undefined];
    // The second one finds something wrong, and the third one would not.
    const renew = async () => {
        problem = ++asked === 2 ? 'the calibration has failed' : undefined;
    };
    const problemOf = (_, group) => (group === 'P-GL' ? problem : undefined);
    const demos = ['a', 'b', 'c'].map((id) => demoOf(id, { copies: 1 }));
    await withSession(bench, async ({ session, store }) => {
        await session.demos(demos, ['P-GL', 'P-GPU']);
        const timed = bench.jobs.filter(({ metric }) => metric === 'time').map(({ id, group }) => `${id} ${group}`);
        assert.deepEqual([...new Set(timed)].sort(), ['a P-GL', 'a P-GPU', 'b P-GPU', 'c P-GPU']);
        assert.deepEqual(session.failures, [{ id: 'everything from b on', group: 'P-GL', metric: 'time', problem: 'the calibration has failed' }]);
        const noted = store.runs.filter(({ metric }) => metric === 'calibration');
        assert.deepEqual(noted.map(({ id, group, result }) => [id, group, result.problem]), ['b', 'c'].map((id) => [id, 'P-GL', 'the calibration has failed']));
    }, { renew, problemOf });
});

test('what does not look like PixiJS, or is not calibrated, is not measured', async () => {
    const bench = new FakeBench();
    bench.differs = ['R-GL'];
    const problemOf = (metric, group) => (group === 'R-GPU' ? 'not calibrated' : undefined);
    await withSession(bench, async ({ session }) => {
        await session.demos([demoOf('a', { copies: 1 })], ALL);
        assert.deepEqual([...new Set(bench.times(1))].sort(), ['P-GL', 'P-GPU', 'R-N']);
        const problems = session.failures.map(({ group, metric, problem }) => [group, metric, problem]);
        assert.deepEqual(problems, [['R-GPU', 'time', 'not calibrated'], ['R-GL', 'picture', 'differs']]);
    }, { problemOf });
});

test('a demo whose pictures were refused is compared again the next time', async () => {
    const bench = new FakeBench();
    bench.differs = ['R-GL'];
    await withSession(bench, async ({ session }, open) => {
        await session.demos([demoOf('a', { copies: 1 })], ALL);
        assert.equal(bench.times(1).includes('R-GL'), false);
        bench.differs = [];
        const again = open().session;
        await again.demos([demoOf('a', { copies: 1 })], ALL);
        assert.deepEqual(again.failures, []);
        // All times are the same, so five others decide.
        assert.equal(bench.times(1).filter((group) => group === 'R-GL').length, 3 + 5);
        assert.deepEqual(bench.jobs.filter(({ metric }) => metric === 'picture').map(({ groups }) => groups), [['R-GPU', 'R-GL', 'R-N'], ['R-GL']]);
    });
});

test('the check runs rpixi with all copies, and never looks at the time', async () => {
    const bench = new FakeBench();
    await withSession(bench, async ({ session }) => {
        await session.check([demoOf('a', { copies: 64 }), demoOf('c', { copies: 4 })], ALL);
        assert.deepEqual(bench.jobs.map(({ group, id, copies, metric }) => [group, id, copies, metric]), [
            ['R-GPU', 'a', 64, 'draws'],
            ['R-GL', 'a', 64, 'draws'],
            ['R-N', 'a', 64, 'draws'],
        ]);
    });
});

test('there are as many copies as P-GL needs for 4 ms', async () => {
    const bench = new FakeBench();
    bench.timeOf = (_, copies) => copies / 4;
    await withSession(bench, async ({ session }) => {
        const found = await session.copies([demoOf('a'), demoOf('b')]);
        assert.deepEqual(found.a, { copies: 16, light: false, failed: [], times: { 1: 0.25, 4: 1, 16: 4 } });
        assert.ok(bench.jobs.every(({ group }) => !group || group === 'P-GL'));
    });
    const light = new FakeBench();
    light.timeOf = () => 0.1;
    await withSession(light, async ({ session }) => {
        const { a } = await session.copies([demoOf('a')]);
        assert.deepEqual([a.copies, a.light], [256, true]);
    });
});

test('a number of copies with which PixiJS fails is a result, and any other failure is none', async () => {
    const bench = new FakeBench();
    bench.timeOf = (_, copies) => {
        if (copies === 16) throw new Error('no frame came');
        return 1;
    };
    await withSession(bench, async ({ session }) => {
        assert.deepEqual(await session.copies([demoOf('a')]), {});
        assert.deepEqual(session.failures.map(({ id, problem }) => [id, problem]), [['a/16', 'no frame came']]);
    });
    bench.cannotRun = [16];
    await withSession(bench, async ({ session }) => {
        const { a } = await session.copies([demoOf('a')]);
        assert.deepEqual([a.copies, a.light], [4, true]);
        assert.deepEqual(session.failures, []);
    });
});

test('a demo is measured again if anything changes that runs for it', async () => {
    const reference = mkdtempSync(join(tmpdir(), 'rpixi-reference-'));
    const put = (name, text) => {
        mkdirSync(dirname(join(reference, name)), { recursive: true });
        writeFileSync(join(reference, name), text);
    };
    const files = ['npm/pixi.js/dist/pixi.min.mjs', 'npm/gsap/index.js', 'npm/gsap/src/all.mjs', 'demos/a.ts', 'demos/shared.ts', 'demos/a.png'];
    const [web, native, pictures] = ['web/demos.js', 'native', 'pictures'];
    const unrelated = ['npm/gsap/README.md', 'npm/three/index.js'];
    for (const name of [...files, ...unrelated, web, native, pictures]) put(name, 'before');
    const places = {
        reference,
        sourcesOf: async ({ source }) => [source, 'demos/shared.ts'],
        builds: async () => [web, native, pictures].map((name) => join(reference, name)),
    };
    const demo = demoOf('a', { source: 'demos/a.ts', assets: ['demos/a.png'], packages: ['gsap'], copies: 4 });
    const manifest = { patch: [], font: [] };
    const both = (own = demo, list = manifest) =>
        Promise.all([false, true].map((onlyPixi) => demoFingerprint(list, own, { onlyPixi }, places)));
    try {
        const [all, pixi] = await both();
        assert.notEqual(all, pixi);
        const names = (await filesOfDemo(demo, { onlyPixi: true }, places)).map((file) => file.split('/').slice(-3).join('/'));
        const ours = ['page/demo.js', 'page/gpu.js', 'driver/demos.mjs', 'driver/chrome.mjs', 'driver/recorder.mjs'];
        const shared = ['page/run.html', 'page/runner.js', 'page/witness.js', 'driver/pages.mjs', 'driver/capture.mjs', 'driver/server.mjs'];
        for (const name of ours) assert.ok(names.includes(`benchmarks/${name}`), name);
        for (const name of shared) assert.ok(names.includes(`demos/${name}`), name);
        for (const name of [...files, web, native, pictures]) {
            put(name, 'after');
            const isOurs = !files.includes(name);
            const [changed, changedPixi] = await both();
            assert.notEqual(changed, all, name);
            // Or looking for the number of copies would start again with every build.
            assert.equal(changedPixi === pixi, isOurs, name);
            put(name, 'before');
        }
        for (const name of unrelated) put(name, 'after');
        // The number of copies is found after the first measurements.
        const found = { ...demo, copies: 16, light: true, copies_failed: [{ copies: 64 }] };
        assert.deepEqual(await both(found), [all, pixi]);
        const others = [
            both({ ...demo, input: [{ step: 1, type: 'move' }] }),
            both(demo, { ...manifest, patch: [{ file: 'demos/a.ts' }] }),
            both(demo, { ...manifest, font: [{ families: ['Arial'] }] }),
        ];
        for (const [changed, changedPixi] of await Promise.all(others)) assert.ok(changed !== all && changedPixi !== pixi);
    } finally {
        rmSync(reference, { recursive: true });
    }
});

const ENVIRONMENT = { build: { commit: 'abc' } };
const CALIBRATION = { options: OPTIONS, checks: [], floor: {} };

function reportOf(demos, times, { options = OPTIONS, more = [], calibration = CALIBRATION, ported = demos.map(({ id }) => id) } = {}) {
    const runs = Object.entries(times).flatMap(([key, list]) => {
        const [id, copies, group] = key.split(' ');
        return list.map(([frameMs, cpuMs, problem], i) => ({
            id: `${id}/${copies}`,
            group,
            metric: 'time',
            repetition: i + 1,
            fingerprint: 'new',
            options,
            problem,
            result: resultOf(frameMs, cpuMs),
        }));
    });
    const ids = demos.flatMap(({ id }) => ['', '/1', '/4', '/16'].map((end) => id + end));
    const fingerprints = new Map(ids.map((id) => [id, 'new']));
    const own = more.map((run) => ({ repetition: 1, fingerprint: 'new', options, ...run }));
    return renderDemos(exportData({ runs: [...own, ...runs], environment: ENVIRONMENT, calibration, fingerprints }), demos, ported);
}

const three = (time, cpu) => [0, 1, 2].map((i) => [time + i / 1000, cpu]);
const rowOf = (text, title, id) => text.split(title)[1].split('\n').find((line) => line.startsWith(`| ${id} |`));

test('the overview only counts enlarged demos, and leaves times without a ratio out of the mean', () => {
    const only = demoOf('c', { copies: 16, p_gpu: 'unsupported' });
    const demos = [demoOf('a', { copies: 16 }), demoOf('b', { copies: 4 }), only, demoOf('d')];
    const text = reportOf(demos, {
        'a 1 P-GPU': three(1, 1), 'a 1 R-GPU': three(9, 9),
        'a 16 P-GPU': three(8, 4), 'a 16 R-GPU': three(4, 1),
        'b 4 P-GPU': three(8, 4), 'b 4 R-GPU': three(1, 0.03),
        'c 16 R-GPU': three(8, 4),
    });
    assert.match(text, /\| Time per frame, R-GPU and P-GPU \| 4 ms or more \| 2 \| 2 \| 0 \| 0 \| 0 \| 4\.00× as fast \|/);
    assert.match(text, /\| Time of the main thread, R-GPU and P-GPU \| 4 ms or more \| 2 \| 2 \| 0 \| 0 \| 0 \| 4\.00× as fast, without 1 that is too short for a ratio \|/);
    assert.match(text, /\| Time per frame, R-GL and P-GL \| 4 ms or more \| 0 \| 0 \| 0 \| 0 \| 0 \| – \|/);
    assert.match(text, /Where rpixi is slower: nowhere\./);
    // Demos have no separate measurement of process CPU time.
    assert.doesNotMatch(text, /not compared \(waiting/);
    // None is left out, whatever the reason is.
    assert.match(rowOf(text, 'Enlarged: time per frame', 'c'), /P-GPU: PixiJS does not support it/);
    assert.match(text, /## Not measured\n\n- d: not measured yet\n/);
});

test('demos that are not ported yet say so, and what they need', () => {
    const demos = [demoOf('a', { copies: 16 }), demoOf('b', { features: ['M5: pointer events', 'M6b: MeshRope'] })];
    const text = reportOf(demos, { 'a 16 P-GPU': three(8, 4) }, { ported: [] });
    assert.match(rowOf(text, 'Enlarged: time per frame', 'a'), /\| rpixi: not ported yet \(needs M4: Text\);/);
    assert.match(text, /\n- b: not ported yet \(needs M5: pointer events; M6b: MeshRope\)\n/);
});

test('the overview has what is slower or the same, and both belong to the mean', () => {
    const demos = ['a', 'b', 'c'].map((id) => demoOf(id, { copies: 16 }));
    const text = reportOf(demos, {
        'a 16 P-GL': three(8, 4), 'a 16 R-GL': three(4, 4),
        'b 16 P-GL': three(5, 4), 'b 16 R-GL': three(20, 4),
        'c 16 P-GL': three(5.1, 4), 'c 16 R-GL': three(5, 4),
    });
    assert.match(text, /\| Time per frame, R-GL and P-GL \| 4 ms or more \| 3 \| 1 \| 1 \| 1 \| 0 \| 0\.80× as fast \|/);
    assert.match(rowOf(text, 'Enlarged: time per frame', 'b'), /\*\*4\.00× slower\*\*/);
    assert.match(text, /Where rpixi is slower:\n\n- b, R-GL, time per frame: 4\.00×\n\n## /);
    assert.doesNotMatch(text, /\| less \|/);
});

test('demos that stay light for PixiJS are counted apart, with what is slower', () => {
    // What they take today does not matter, or a demo could be in another group each time.
    const demos = [demoOf('a', { copies: 16, light: false }), demoOf('b', { copies: 16, light: true }), demoOf('c', { copies: 16, light: true })];
    const text = reportOf(demos, {
        'a 16 P-GL': three(3.9, 2), 'a 16 R-GL': three(1.3, 1),
        'b 16 P-GL': three(4.1, 2), 'b 16 R-GL': three(8.2, 1),
        'c 16 P-GPU': three(3, 2), 'c 16 R-GPU': three(2, 1),
    });
    assert.match(text, /\| Time per frame, R-GL and P-GL \| 4 ms or more \| 1 \| 1 \| 0 \| 0 \| 0 \| 3\.00× as fast \|/);
    assert.match(text, /\| Time per frame, R-GL and P-GL \| less \| 1 \| 0 \| 0 \| 1 \| 0 \| 0\.50× as fast \|/);
    assert.match(text, /\| Time per frame, R-GPU and P-GPU \| 4 ms or more \| 0 \|.*\n(.*\n)*\| Time per frame, R-GPU and P-GPU \| less \| 1 \| 1 \|/);
    assert.match(text, /Where rpixi is slower: nowhere\.\n\nWhere rpixi is slower, with the demos that P-GL needs less than 4 ms for:\n\n- b, R-GL, time per frame: 2\.00×\n\n## /);
    assert.match(rowOf(text, 'Enlarged: time per frame', 'b'), /P-GL needs less than 4 ms even so/);
    assert.doesNotMatch(rowOf(text, 'Enlarged: time per frame', 'a'), /less than 4 ms/);
});

test('a demo that hardly takes longer than a single sprite is not compared', () => {
    // The lower one counts for both.
    const calibration = { ...CALIBRATION, floor: { 'P-GPU': { frame: 1, cpu: 0 }, 'R-GPU': { frame: 4, cpu: 0 } } };
    const demos = ['a', 'b', 'c', 'd'].map((id) => demoOf(id, { copies: 16 }));
    const times = {
        'a 16 P-GPU': three(1.5, 1), 'a 16 R-GPU': three(1.9, 1),
        'b 16 P-GPU': three(3, 1), 'b 16 R-GPU': three(2.1, 1),
        'c 16 P-GPU': three(1.5, 1), 'c 16 R-GPU': three(7, 1),
        'd 16 P-GPU': three(1.5, 1), 'd 16 R-GPU': three(1.2, 1),
    };
    const text = reportOf(demos, times, { calibration });
    assert.match(rowOf(text, 'Enlarged: time per frame', 'a'), /near the limit of measuring, 0\.400 ms longer/);
    assert.match(rowOf(text, 'Enlarged: time per frame', 'd'), /near the limit of measuring, 0\.300 ms shorter/);
    // It is certain that it is slower, but not how many times.
    assert.match(rowOf(text, 'Enlarged: time per frame', 'c'), /\*\*5\.500 ms slower\*\*/);
    assert.match(text, /\| Time per frame, R-GPU and P-GPU \| 4 ms or more \| 4 \| 1 \| 0 \| 1 \| 2, of which rpixi takes longer for 1 \| 1\.43× as fast, without 1 that is too short for a ratio \|/);
    assert.match(text, /Where rpixi is slower:\n\n- c, R-GPU, time per frame: 5\.500 ms more\n- a, R-GPU, time per frame: 0\.400 ms more, near the limit of measuring\n\n/);
    // The main thread is compared as usual.
    assert.match(text, /\| Time of the main thread, R-GPU and P-GPU \| 4 ms or more \| 4 \| 0 \| 4 \| 0 \| 0 \|/);
});

test('the overview tells which demos are not in its numbers, and which are slower as they are', () => {
    const demos = ['a', 'b', 'c', 'd'].map((id) => demoOf(id, { copies: 16 }));
    Object.assign(demos[2], { p_gpu: 'unsupported' });
    Object.assign(demos[3], { copies: 1 });
    const crashed = [0, 1, 2].map(() => [0, 0, 'the page crashed']);
    const text = reportOf(demos, {
        'a 16 P-GPU': three(8, 4), 'a 16 R-GPU': three(4, 2), 'a 16 P-GL': three(8, 4), 'a 16 R-GL': three(8.1, 4),
        'a 1 P-GPU': three(8, 1), 'a 1 R-GPU': three(8, 3),
        'b 16 P-GPU': three(8, 4), 'b 16 R-GPU': crashed, 'b 16 P-GL': three(8, 4), 'b 16 R-GL': three(4, 2),
        'd 1 P-GPU': three(8, 1), 'd 1 R-GPU': three(16, 3), 'd 1 P-GL': three(8, 4), 'd 1 R-GL': three(4, 2),
    });
    assert.match(text, /\n- R-GPU and P-GPU, 1 of 3: b\n- R-GL and P-GL, 1 of 4: c\n\nWhere rpixi is slower:/);
    assert.match(text, /\| Time per frame, R-GL and P-GL \| 4 ms or more \| 3 \| 2 \| 1 \(rpixi takes longer for 1\) \| 0 \|/);
    assert.match(text, /Where rpixi is slower:\n\n- d, R-GPU, time of the main thread: 3\.00×\n- d, R-GPU, time per frame: 2\.00×\n\n/);
    assert.match(text, /with the demos as they are:\n\n- a, R-GPU, time of the main thread: 3\.00×\n\n## /);
});

test('if a comparison was close, only the later repetitions decide', () => {
    const demos = [demoOf('a', { copies: 16 })];
    const late = (time) => [...three(time, 2), ...[0, 1, 2, 3, 4].map((i) => [time * 2 + i / 1000, 2])];
    const text = reportOf(demos, { 'a 16 P-GL': late(5.5), 'a 16 R-GL': late(5) });
    assert.match(rowOf(text, 'Enlarged: time per frame', 'a'), /\| 11\.0 \(11\.0–11\.0\) \| 10\.0 \(10\.0–10\.0\) \| \*\*1\.10× faster\*\* \|/);
    const incomplete = late(5).map((run, i) => (i === 7 ? [...run, 'busy'] : run));
    const without = reportOf(demos, { 'a 16 P-GL': late(5.5), 'a 16 R-GL': incomplete });
    assert.doesNotMatch(rowOf(without, 'Enlarged: time per frame', 'a'), /faster/);
});

test('three close repetitions decide nothing while the others are missing', () => {
    const demos = [demoOf('a', { copies: 16 }), demoOf('b', { copies: 16 })];
    const text = reportOf(demos, { 'a 16 P-GL': three(5.5, 2), 'a 16 R-GL': three(5, 2), 'b 16 P-GL': three(10, 2), 'b 16 R-GL': three(5, 2) });
    const row = rowOf(text, 'Enlarged: time per frame', 'a');
    assert.doesNotMatch(row, /faster/);
    assert.match(row, /R-GL and P-GL are close, and the 5 repetitions that decide are missing/);
    assert.match(text, /\| Time per frame, R-GL and P-GL \| 4 ms or more \| 1 \| 1 \|/);
});

test('the notes tell which repetitions are missing', () => {
    const times = { 'a 16 P-GL': three(9, 2), 'a 16 R-GL': [[5, 2], [5, 2], [5, 2, 'other programs were busy']] };
    const row = rowOf(reportOf([demoOf('a', { copies: 16 })], times), 'Enlarged: time per frame', 'a');
    assert.match(row, /R-GL: only 2 of 3 repetitions, other programs were busy/);
});

test('the notes also tell why a demo was not measured as it is', () => {
    const crashed = [0, 1, 2].map(() => [0, 0, 'the page crashed\nat line 1']);
    const text = reportOf([demoOf('a', { copies: 16 })], {
        'a 16 P-GL': three(9, 2), 'a 16 R-GL': three(5, 2),
        'a 1 P-GL': three(9, 2), 'a 1 R-GL': crashed, 'a 1 R-GPU': [[5, 2], [5, 2, 'other programs were busy'], [5, 2]],
    });
    assert.match(rowOf(text, 'As they are: time of the main thread', 'a'), /\| R-GPU: only 2 of 3 repetitions, other programs were busy; R-GL: not measured, the page crashed \|$/);
    assert.doesNotMatch(rowOf(text, 'Enlarged: time per frame', 'a'), /crashed|busy/);
});

test('a group that was left out after a calibration is named, with the demo it begins with', () => {
    const demos = ['a', 'b', 'c', 'd'].map((id) => demoOf(id, { copies: 16 }));
    const noted = (id, time) => ({ id, group: 'R-GL', metric: 'calibration', time, result: { problem: 'twice as many pixels, 2.51 instead of 2' } });
    const all = Object.fromEntries(['a', 'd'].flatMap((id) => [1, 16].map((copies) => [`${id} ${copies} R-GL`, three(5, 2)])));
    const history = [
        { time: '2026-01-01T20:00:00.000Z', groups: ['P-GL', 'R-GL'], problems: [] },
        { time: '2026-01-02T08:00:00.000Z', groups: ['P-GL', 'R-GL'], problems: [{ group: 'R-GL', metric: 'time', problem: 'twice as many pixels, 2.51 instead of 2' }] },
    ];
    // It was measured with d on another day.
    const more = [noted('b', '2026-01-02T08:10:00Z'), noted('c', '2026-01-02T08:20:00Z'), noted('d', '2026-01-02T08:30:00Z')];
    const text = reportOf(demos, all, { more, calibration: { ...CALIBRATION, history } });
    assert.match(text, /## Overview\n\n.*\n\n\*\*R-GL was left out\*\*, of 2 demos from b on: twice as many pixels, 2\.51 instead of 2\.\n/);
    assert.match(rowOf(text, 'Enlarged: time per frame', 'b'), /R-GL: not measured, twice as many pixels/);
    assert.doesNotMatch(rowOf(text, 'Enlarged: time per frame', 'd'), /R-GL: not measured/);
    assert.match(text, /\n- 2026-01-01 20:00 UTC, P-GL, R-GL: everything was right\n- 2026-01-02 08:00 UTC, P-GL, R-GL: \*\*R-GL\*\*, time, twice as many pixels, 2\.51 instead of 2\n/);
});

test('of several reasons, the last one counts', () => {
    const demos = [demoOf('a', { copies: 16 })];
    const crash = { id: 'a/16', group: 'R-GL', metric: 'time', time: '2026-01-03T00:00:00Z', problem: 'the page crashed' };
    const noted = { id: 'a', group: 'R-GL', metric: 'calibration', result: { problem: 'not calibrated' } };
    const noteOf = (time) => rowOf(reportOf(demos, {}, { more: [crash, { ...noted, time }] }), 'Enlarged: time per frame', 'a');
    assert.match(noteOf('2026-01-02T00:00:00Z'), /R-GL: not measured, the page crashed/);
    assert.match(noteOf('2026-01-04T00:00:00Z'), /R-GL: not measured, not calibrated/);
});

test('the notes tell what was wrong, and when the GPU decides', () => {
    const failed = [{ copies: 64, cell: 'p_gpu', reason: 'ubo batch got too big' }];
    const demos = [demoOf('a', { copies: 16, copies_failed: failed, adapted: 'a | b', r_n: 'n/a', not_applicable: 'no HTML' })];
    const picture = { id: 'a', group: 'R-GL', metric: 'picture', result: { problem: 'step 1: differs' } };
    const text = reportOf(demos, { 'a 16 P-GL': three(3, 1), 'a 16 R-GPU': three(3, 2) }, { more: [picture] });
    const row = rowOf(text, 'Enlarged: time per frame', 'a');
    for (const note of ['R-GL: not measured, step 1: differs', 'R-N: n/a, no HTML', 'adapted: a \\| b', 'PixiJS fails with 64 copies: ubo batch got too big', 'limited outside the main thread: P-GL']) {
        assert.ok(row.includes(note), note);
    }
    assert.ok(!row.includes('P-GL, R-GPU'));
});

test('whether the main thread limits a demo depends on its mean, as the time per frame does', () => {
    // Most frames are short, and a few take all the time.
    const uneven = [[500, 90], [30_000, 10]];
    const run = (group, cpuUs) => [1, 2, 3].map((repetition) => ({ id: 'a/16', group, metric: 'time', repetition, result: { ...resultOf(4, 1), cpuUs } }));
    const more = [...run('P-GL', uneven), ...run('R-GL', [[500, 100]])];
    const row = rowOf(reportOf([demoOf('a', { copies: 16 })], {}, { more }), 'Enlarged: time per frame', 'a');
    assert.match(row, /limited outside the main thread: R-GL \|$/);
});

test('a report with other steps than in a formal run is a trial', () => {
    const textWith = (options) => reportOf([demoOf('a', { copies: 16 })], { 'a 16 P-GL': three(8, 4) }, { options: { ...OPTIONS, ...options } });
    assert.match(textWith({ until: 900 }), /Only a trial\*\*, because other steps were measured than in a formal run\./);
    assert.match(textWith({ skip: 10 }), /because other steps were measured/);
    assert.match(textWith({ until: 900, skip: 10 }), /\n- Steps 301 to 900 are measured, .* The first 10 steps of each part do not count\./);
    assert.doesNotMatch(textWith({}), /Only a trial/);
});
