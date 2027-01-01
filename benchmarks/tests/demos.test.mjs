import assert from 'node:assert/strict';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';

import { renderDemos } from '../driver/demo-report.mjs';
import { DemoSession, FULL_DEMOS, SMOKE_DEMOS, canRun, isClose, stepsOf } from '../driver/demos.mjs';
import { exportData } from '../driver/report.mjs';
import { Store } from '../driver/store.mjs';

const CELLS = { p_gpu: 'run', p_gl: 'run', r_gpu: 'full', r_gl: 'full', r_n: 'full' };
const demoOf = (id, more = {}) => ({ id, group: 'objects', enlarge: 'copies', input: [], ...CELLS, ...more });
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

    async run(group, { demo, copies, metric, steps }) {
        this.jobs.push({ group, id: demo.id, copies, metric, steps });
        if (metric === 'draws') return group === 'R-N' ? { stats: [3] } : { counts: [{ all: 3 }] };
        return resultOf(this.timeOf(group, copies, this.jobs.length));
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
        assert.deepEqual(found.a, { copies: 16, failed: [], times: { 1: 0.25, 4: 1, 16: 4 } });
        assert.ok(bench.jobs.every(({ group }) => !group || group === 'P-GL'));
    });
    const light = new FakeBench();
    light.timeOf = () => 0.1;
    await withSession(light, async ({ session }) => assert.equal((await session.copies([demoOf('a')])).a.copies, 256));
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
        assert.equal((await session.copies([demoOf('a')])).a.copies, 4);
        assert.deepEqual(session.failures, []);
    });
});

const ENVIRONMENT = { build: { commit: 'abc' } };
const CALIBRATION = { checks: [], floor: {} };

function reportOf(demos, times, { options = OPTIONS, more = [], calibration = CALIBRATION } = {}) {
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
    return renderDemos(exportData({ runs: [...own, ...runs], environment: ENVIRONMENT, calibration, fingerprints }), demos);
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
    assert.match(text, /\| Time per frame, R-GPU and P-GPU \| 2 \| 2 \| 0 \| 0 \| 0 \| 4\.00× as fast \|/);
    assert.match(text, /\| Time of the processor, R-GPU and P-GPU \| 2 \| 2 \| 0 \| 0 \| 0 \| 4\.00× as fast, without 1 that is too short for a ratio \|/);
    assert.match(text, /\| Time per frame, R-GL and P-GL \| 0 \| 0 \| 0 \| 0 \| 0 \| – \|/);
    // None is left out, whatever the reason is.
    assert.match(rowOf(text, 'Enlarged: time per frame', 'c'), /P-GPU: PixiJS does not support it/);
    assert.match(text, /## Not measured\n\nThese 1: d\./);
});

test('the overview has what is slower or the same, and both belong to the mean', () => {
    const demos = ['a', 'b', 'c'].map((id) => demoOf(id, { copies: 16 }));
    const text = reportOf(demos, {
        'a 16 P-GL': three(8, 4), 'a 16 R-GL': three(4, 4),
        'b 16 P-GL': three(5, 4), 'b 16 R-GL': three(20, 4),
        'c 16 P-GL': three(5.1, 4), 'c 16 R-GL': three(5, 4),
    });
    assert.match(text, /\| Time per frame, R-GL and P-GL \| 3 \| 1 \| 1 \| 1 \| 0 \| 0\.80× as fast \|/);
    assert.match(rowOf(text, 'Enlarged: time per frame', 'b'), /\*\*4\.00× slower\*\*/);
});

test('a demo that hardly takes longer than a single sprite is not compared', () => {
    const calibration = { ...CALIBRATION, floor: { 'P-GPU': { frame: 1, cpu: 0 }, 'R-GPU': { frame: 1, cpu: 0 } } };
    const demos = ['a', 'b', 'c'].map((id) => demoOf(id, { copies: 16 }));
    const times = {
        'a 16 P-GPU': three(1.5, 1), 'a 16 R-GPU': three(1.9, 1),
        'b 16 P-GPU': three(3, 1), 'b 16 R-GPU': three(2.1, 1),
        'c 16 P-GPU': three(1.5, 1), 'c 16 R-GPU': three(9, 1),
    };
    const text = reportOf(demos, times, { calibration });
    assert.match(rowOf(text, 'Enlarged: time per frame', 'a'), /near the limit of measuring/);
    // It is certain that it is slower, but not how many times.
    assert.match(rowOf(text, 'Enlarged: time per frame', 'c'), /\*\*7\.500 ms slower\*\*/);
    assert.match(text, /\| Time per frame, R-GPU and P-GPU \| 3 \| 1 \| 0 \| 1 \| 1 \| 1\.43× as fast, without 1 that is too short for a ratio \|/);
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
    assert.match(text, /\| Time per frame, R-GL and P-GL \| 1 \| 1 \|/);
});

test('the notes tell which repetitions are missing', () => {
    const times = { 'a 16 P-GL': three(9, 2), 'a 16 R-GL': [[5, 2], [5, 2], [5, 2, 'other programs were busy']] };
    const row = rowOf(reportOf([demoOf('a', { copies: 16 })], times), 'Enlarged: time per frame', 'a');
    assert.match(row, /R-GL: only 2 of 3 repetitions, other programs were busy/);
});

test('the notes tell what was wrong, and when the GPU decides', () => {
    const failed = [{ copies: 64, cell: 'p_gpu', reason: 'ubo batch got too big' }];
    const demos = [demoOf('a', { copies: 16, copies_failed: failed, adapted: 'a | b', r_n: 'n/a', not_applicable: 'no HTML' })];
    const picture = { id: 'a', group: 'R-GL', metric: 'picture', result: { problem: 'step 1: differs' } };
    const text = reportOf(demos, { 'a 16 P-GL': three(3, 1), 'a 16 R-GPU': three(3, 2) }, { more: [picture] });
    const row = rowOf(text, 'Enlarged: time per frame', 'a');
    for (const note of ['R-GL: not measured, step 1: differs', 'R-N: n/a, no HTML', 'adapted: a \\| b', 'PixiJS fails with 64 copies: ubo batch got too big', 'P-GL only needs 3.00 ms', 'GPU limited: P-GL']) {
        assert.ok(row.includes(note), note);
    }
    assert.ok(!row.includes('P-GL, R-GPU'));
});
