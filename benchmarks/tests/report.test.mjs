import assert from 'node:assert/strict';
import { test } from 'node:test';

import { compareAll, exportData as exportAll, renderReport } from '../driver/report.mjs';
import { FULL } from '../driver/session.mjs';

const OPTIONS = { ...FULL, headless: false, chrome: 'Chrome/1', pixi: '8.24.0' };
const BUILD = { commit: 'abc', hasChanges: false, rustc: 'rustc 1', wasmOpt: '-Oz', hasSimd: false };
const ENVIRONMENT = { processor: 'Some', cores: 8, memoryGb: 16, system: 'macOS 1', build: BUILD };
const TIME = '2026-01-01T20:00:00.000Z';
const CALIBRATION = {
    options: OPTIONS,
    checks: [{ metric: 'time', name: 'twice as many', group: 'P-GL', value: 2.01, expected: 2, isRight: true, time: TIME }],
    floor: { 'P-GL': { frame: 0.1, cpu: 0.05 } },
    history: [{ time: TIME, groups: ['P-GL'], problems: [] }],
};
const IDS = ['sprites/moving/1000', 'sprites/moving/2000'];
const SCENES = [{ name: 'sprites', title: 'Sprites', measures: 'Something.', variants: { moving: {} } }];

function exportData(runs, { calibration = CALIBRATION, fingerprint = 'new' } = {}) {
    const fingerprints = new Map(IDS.map((id) => [id, fingerprint]));
    return exportAll({ runs, environment: ENVIRONMENT, calibration, fingerprints });
}

function runsOf(count, group, frameMs, { fingerprint = 'new', more = {} } = {}) {
    return [0, 1, 2, 3, 4].map((i) => ({
        id: `sprites/moving/${count}`,
        group,
        metric: 'time',
        repetition: i + 1,
        fingerprint,
        options: OPTIONS,
        result: { frameMs: frameMs + i / 1000, heldMs: frameMs * 0.9, cpuUs: CPU(frameMs), changeMs: frameMs / 4 },
        ...more,
    }));
}

/** The median is half of the time per frame, and a few frames take much longer. */
const CPU = (frameMs) => [[frameMs * 500, 94], [frameMs * 2000, 4], [frameMs * 3000, 2]];

const RUNS = [
    ...runsOf(1000, 'P-GPU', 10),
    ...runsOf(1000, 'R-GPU', 5),
    ...runsOf(1000, 'P-GL', 4),
    ...runsOf(1000, 'R-GL', 8),
    ...runsOf(2000, 'P-GPU', 20),
    ...runsOf(2000, 'R-GPU', 10),
];

test('the report has the medians, what they mean, and where rpixi is slower', () => {
    const text = renderReport(exportData(RUNS), SCENES);
    assert.match(text, /\| 1000 \| 10\.0 \(10\.0–10\.0\) \| 5\.00 \(5\.00–5\.00\) \| \*\*2\.00× faster\*\* \|/);
    assert.match(text, /\*\*2\.00× slower\*\*/);
    assert.match(text, /- sprites\/moving\/1000, R-GL, time per frame: 2\.00×/);
    assert.match(text, /P-GPU 1,66\d, .*R-GPU more than 2,000/);
    assert.doesNotMatch(text, /Only a trial/);
});

test('only what was measured with the present build is used, also if another one was measured later', () => {
    const other = runsOf(1000, 'R-GPU', 50, { fingerprint: 'other' });
    for (const runs of [[...other, ...RUNS], [...RUNS, ...other]]) {
        const data = exportData(runs);
        assert.equal(data.runs.length, RUNS.length);
        assert.doesNotMatch(renderReport(data, SCENES), /50\.0/);
    }
});

test('only readings from measured renderers confirm resource collection was off', () => {
    const runs = runsOf(1000, 'P-GL', 1);
    const report = () => renderReport(exportData(runs), SCENES);
    assert.match(report(), /not confirmed off in 5 of 5 runs/);
    for (const run of runs) run.result.scheduledGc = false;
    runs.push({ ...runs[0], metric: 'picture', result: { scheduledGc: true } });
    assert.match(report(), /Scheduled resource collection was off in every measured renderer/);
    runs[3].result.scheduledGc = true;
    assert.match(report(), /not confirmed off in 1 of 5 runs/);
    delete runs[1].result.scheduledGc;
    assert.match(report(), /not confirmed off in 2 of 5 runs/);
});

test('the time of the main thread is not the time per frame, and has quantiles of its own', () => {
    const text = renderReport(exportData(RUNS), SCENES);
    const [, cpu] = text.split('Time of the main thread per frame in ms, with one frame at a time:');
    assert.match(cpu, /\| 1000 \| 5\.00 \(5\.00–5\.00\) \| 2\.50 \(2\.50–2\.50\) \|/);
    const [, changes] = text.split('Of this, for changing the scene');
    assert.match(changes, /\| 1000 \| 2\.50 \(2\.50–2\.50\) \| 1\.25/);
    assert.doesNotMatch(text, /Pose update|Draw and submit/);
    const [, quantiles] = text.split('95 and 99 % of these frames');
    assert.match(quantiles, /\| 1000 \| 20\.0 \/ 30\.0 \| 8\.00 \/ 12\.0 \|/);
    // How long the calls take together with waiting is only told.
    const [, held] = text.split('so this is not compared:');
    assert.match(held, /^\n\n\| Objects \| P-GPU \| P-GL \| R-GPU \| R-GL \| R-N \|\n.*\n\| 1000 \| 9\.00 \(9\.00–9\.00\) \| 3\.60 /);
});

test('Spine reports the medians of pose and draw samples side by side, including tiny poses', () => {
    const id = 'spine/walk/10';
    const scenes = [{ name: 'spine', title: 'Spine', measures: 'Walking.', variants: { walk: {} } }];
    const groups = ['P-GPU', 'P-GL', 'R-GPU', 'R-GL', 'R-N'];
    const runs = groups.flatMap((group, index) => runsOf(10, group, 1).map((run, i) => ({
        ...run, id, result: {
            ...run.result, changeMs: 0.001, drawMs: index + [3, 7, 8, 4, 6][i],
            cpuUs: [[9000, 1], [11000, 1], [18000, 1]],
        },
    })));
    const environment = { ...ENVIRONMENT, build: { ...BUILD, spine: true } };
    const data = exportAll({ runs, environment, calibration: CALIBRATION, fingerprints: new Map([[id, 'new']]) });
    const text = renderReport(data, scenes);
    assert.match(text, /benchmark build includes Spine/);
    assert.ok(text.includes('| Objects | Group | Pose update (ms) | Draw and submit (ms) |'));
    assert.ok(text.includes('| 10 | P-GPU | 0.001 (0.001–0.001) | 6.00 (3.00–8.00) |'));
    assert.ok(text.includes('| 10 | R-N | 0.001 (0.001–0.001) | 10.0 (7.00–12.0) |'));
    for (const group of groups) assert.ok(text.includes(`| 10 | ${group} | 0.001`));
    assert.doesNotMatch(text, /Of this, for changing the scene/);
});

test('Spine reports exclude old startup and size records without altering the default runs', () => {
    const runs = [
        { id: 'start', metric: 'start', group: 'R-GPU', result: { firstFrameMs: 123 } },
        { id: 'size', metric: 'size', result: { WASM: { raw: 4096, gzip: 2048, brotli: 1024 } } },
    ].map((run) => ({ ...run, options: OPTIONS, fingerprint: 'same', repetition: 1 }));
    const fingerprints = new Map(runs.map(({ id }) => [id, 'same']));
    const before = structuredClone(runs);
    const make = (spine) => exportAll({ runs, fingerprints, environment: { ...ENVIRONMENT, build: { ...BUILD, spine } } });
    assert.equal(make(true).runs.length, 0);
    assert.deepEqual(runs, before);
    const text = renderReport(make(false), SCENES);
    assert.match(text, /default benchmark build omits Spine/);
    assert.match(text, /## Download/);
    assert.match(text, /## First frame/);
});

test('what the processes use is listed for the page and the GPU, and where rpixi uses more, but not compared', () => {
    const using = (runs, page, gpu) => runs.map((run, i) => ({ ...run, result: { ...run.result, used: { page: page + i / 1000, gpu } } }));
    const runs = [
        ...using(runsOf(1000, 'P-GPU', 10), 8, 3), ...using(runsOf(1000, 'R-GPU', 5), 9, 1),
        ...using(runsOf(1000, 'P-GL', 4), 3, 2), ...using(runsOf(1000, 'R-GL', 4), 3, 2.5),
        ...runsOf(1000, 'R-N', 1),
    ];
    const text = renderReport(exportData(runs), SCENES);
    const [, used] = text.split('What the processes of Chrome use of the processor per frame, in ms');
    assert.match(used, /is not compared:\n\n\| Objects \| P-GPU, page \| P-GPU, GPU process \| P-GL, page \| P-GL, GPU process \| R-GPU, page \| R-GPU, GPU process \| R-GL, page \| R-GL, GPU process \|\n/);
    assert.match(used, /\n\| 1000 \| 8\.00 \(8\.00–8\.00\) \| 3\.00 \(3\.00–3\.00\) \| 3\.00 \(3\.00–3\.00\) \| 2\.00 /);
    assert.match(text, /use more of the processor with rpixi here, per frame:\n\n- sprites\/moving\/1000, R-GL: 5\.50 ms instead of 5\.00\n\n/);
    assert.match(text, /Of 4 comparisons,/);
    assert.doesNotMatch(renderReport(exportData(RUNS), SCENES), /processes of Chrome/);
});

test('missing process data excludes only the affected main thread comparison', () => {
    const problem = 'the calibration has failed: a delay, 1.50 instead of 2';
    const without = (run) => ({ ...run, result: { ...run.result, usedProblem: problem } });
    const runs = RUNS.map((run) => {
        const affected = run.group === 'R-GPU' && run.id === IDS[0];
        if (affected && run.repetition <= 2) return without(run);
        // The remaining three repetitions alone would suggest waiting.
        return { ...run, result: { ...run.result, used: { page: affected ? 1 : 13, gpu: 1 } } };
    });
    const checks = [...CALIBRATION.checks, { ...CALIBRATION.checks[0], metric: 'processes', group: 'R-GPU', isRight: false }];
    const textOf = (list) => renderReport(exportData(runs, { calibration: { ...CALIBRATION, checks: list } }), SCENES);
    const text = textOf(checks);
    assert.match(text, /\n- What the processes of Chrome use is missing for R-GPU, in 2 of 10 runs: the calibration has failed: a delay, 1\.50 instead of 2\. The report omits the main thread comparison/);
    assert.match(text, /\nSome runs of R-GPU lack the process CPU data needed to detect waiting\. The counts exclude the affected main thread comparisons\./);
    assert.match(text, /\| 1000 \| 10\.0 \(10\.0–10\.0\) \| 5\.00 \(5\.00–5\.00\) \| \*\*2\.00× faster\*\* \|/);
    assert.match(text, /\| 1000 \| 5\.00 \(5\.00–5\.00\) \| 2\.50 \(2\.50–2\.50\) \| not compared \(waiting unknown\) \|/);
    assert.match(text, /Of 5 comparisons, rpixi is faster in 3, slower in 2, and 0 show no significant difference/);
    assert.doesNotMatch(text, /Only a trial|estimated minimum share spent waiting/);
    // A successful calibration after resuming does not restore the missing data of these runs.
    assert.match(textOf(checks.map((check) => ({ ...check, isRight: true }))), /not compared \(waiting unknown\)/);
    // Anything else that is wrong still makes it one.
    assert.match(textOf([...checks, { ...checks[1], metric: 'gpu' }]), /Only a trial/);
    assert.doesNotMatch(renderReport(exportData(RUNS), SCENES), /is missing for|lack the process CPU data/);
});

test('unknown waiting excludes either side and a confirmed wait on the other side takes precedence', () => {
    for (const group of ['P-GL', 'R-GL']) {
        const report = (page) => renderReport(exportData(RUNS.map((run) => {
            if (!run.group.endsWith('-GL')) return run;
            const data = run.group === group ? { usedProblem: 'calibration failed' } : { used: { page, gpu: 1 } };
            return { ...run, result: { ...run.result, ...data } };
        })), SCENES);
        const text = report(13);
        assert.match(text, /\| 2\.00 \(2\.00–2\.00\) \| 4\.00 \(4\.00–4\.00\) \| not compared \(waiting unknown\) \|/);
        assert.match(text, /Of 5 comparisons, rpixi is faster in 4, slower in 1/);
        assert.doesNotMatch(text, /R-GL, main thread:|one side has no complete result/);
        assert.match(text, /R-GL, time per frame: 2\.00×/);
        assert.match(text, /R-GL, changing the scene: 2\.00×/);
        const waiting = report(1);
        assert.match(waiting, /\| 2\.00 \(2\.00–2\.00\) \| 4\.00 \(4\.00–4\.00\) \| not compared \(waiting\) \|/);
        assert.doesNotMatch(waiting, /not compared \(waiting unknown\)/);
    }
});

test('waiting on either side precludes even a verdict of no significant difference', () => {
    const pair = ['R-GL', 'P-GL'];
    const times = { 'R-GL': { median: 2, count: 5 }, 'P-GL': { median: 2, count: 5 } };
    for (const group of pair) {
        const waits = { [group]: { median: 0.3 } };
        assert.deepEqual(compareAll(times, pair, 5, { waits }), { verdict: 'waiting' });
        assert.equal(compareAll(times, pair, 6, { waits }), undefined);
    }
    const waits = { 'P-GL': { median: 0 }, 'R-GPU': { median: 0.5 } };
    assert.equal(compareAll(times, pair, 5, { waits }).verdict, 'same');
});

test('waiting excludes only the affected main thread comparison from the table and counts', () => {
    // The mean of the main thread is 0.61 of the time per frame.
    const runs = RUNS.map((run) => {
        const waits = run.group === 'R-GL' || (run.group === 'P-GPU' && run.repetition <= 2);
        const page = waits ? run.result.frameMs * 0.305 : 13;
        return { ...run, result: { ...run.result, used: { page, gpu: 1 } } };
    });
    const text = renderReport(exportData(runs), SCENES);
    assert.match(text, /\| 2\.00 \(2\.00–2\.00\) \| 4\.00 \(4\.00–4\.00\) \| not compared \(waiting\) \|/);
    assert.match(text, /estimated minimum share spent waiting\.\n\n- sprites\/moving\/1000, R-GL, 50 %\n\n/);
    assert.match(text, /The counts exclude main thread comparisons where either side waited\.\n\n- sprites\/moving\/1000, R-GL, 50 %\n\n/);
    assert.match(text, /Of 5 comparisons, rpixi is faster in 4, slower in 1, and 0 show no significant difference/);
    assert.doesNotMatch(text, /R-GL, main thread:|one side has no complete result/);
    assert.match(text, /R-GL, time per frame: 2\.00×/);
    assert.match(text, /R-GL, changing the scene: 2\.00×/);
    assert.doesNotMatch(renderReport(exportData(RUNS), SCENES), /not compared \(waiting\)|either side waited/);
});

test('a wait on the PixiJS side also excludes an apparent tie', () => {
    const pixi = runsOf(1000, 'P-GL', 10).map((run) => ({ ...run, result: { ...run.result, used: { page: 3.05, gpu: 1 } } }));
    const text = renderReport(exportData([...pixi, ...runsOf(1000, 'R-GL', 10)]), SCENES);
    assert.match(text, /P-GL, 50 %/);
    assert.match(text, /\| not compared \(waiting\) \|/);
    assert.match(text, /rpixi is faster in 0, slower in 0, and 1 show no significant difference/);
});

test('the step of the clock hides differences between single frames, but not between the means of many', () => {
    const text = renderReport(exportData([...runsOf(1000, 'P-GPU', 0.11), ...runsOf(1000, 'R-GPU', 0.1)]), SCENES);
    const [, time, cpu] = text.split(/(?=Time (?:per frame|of the main thread per frame) in ms)/);
    assert.match(time, /\| 1000 \| .* \| \*\*1\.10× faster\*\* \|/);
    assert.match(cpu, /\| 1000 \| .* \| no significant difference \|/);
});

test('the report treats 350 and 370 µs as the same main thread time', () => {
    const runs = (group, us) => runsOf(1000, group, 5).map((run) => ({
        ...run, result: { ...run.result, cpuUs: [[us, 120]] },
    }));
    const report = (us) => renderReport(exportData([...runs('P-GPU', us), ...runs('R-GPU', 350)]), SCENES);
    assert.match(report(370), /0\.370 \(0\.370–0\.370\) \| 0\.350 \(0\.350–0\.350\) \| no significant difference/);
    assert.match(report(371), /0\.371 \(0\.371–0\.371\) \| 0\.350 \(0\.350–0\.350\) \| \*\*1\.06× faster/);
});

test('nothing is concluded from a part of the repetitions, and the report says what is missing', () => {
    const failed = { problem: 'the page crashed', result: undefined };
    const runs = [
        ...runsOf(1000, 'P-GPU', 10),
        runsOf(1000, 'R-GPU', 5)[0],
        ...runsOf(1000, 'R-GPU', 5, { more: failed }).slice(1),
        ...runsOf(1000, 'P-GL', 10),
        ...runsOf(1000, 'R-GL', 5, { more: failed }),
    ];
    const text = renderReport(exportData(runs), SCENES);
    assert.doesNotMatch(text, /faster\*\*/);
    assert.doesNotMatch(text, /## Overview/);
    assert.match(text, /- sprites\/moving\/1000 R-GPU time: 1 of 5 repetitions, the page crashed/);
    assert.match(text, /- sprites\/moving\/1000 R-GL time: 0 of 5 repetitions, the page crashed/);
});

test('what was disturbed is listed, and does not count', () => {
    const disturbed = runsOf(1000, 'R-GPU', 70, { more: { problem: 'busy', attempt: 1 } });
    const data = exportData([...disturbed, ...RUNS]);
    const text = renderReport(data, SCENES);
    assert.doesNotMatch(text, /\| 70\.0/);
    assert.match(text, /\| R-GPU \| 10 \| 5 \| 0 \| 0 \| – \| – \|/);
    assert.match(text, /- sprites\/moving\/1000 R-GPU time #1, attempt 1: 70\.0 ms, busy/);
    assert.equal(data.disturbed[0].result.frameMs, 70);
});

test('the report tells what other programs used during the runs that count', () => {
    const during = (cpu, gpu) => ({ conditions: { others: { cpu: { mean: cpu, most: 2 * cpu }, gpu: gpu && { mean: gpu, most: 3 * gpu, windows: { mean: 4 * gpu, most: 9 * gpu } } } } });
    const runs = [40, 50, 60, 70, 80].map((cpu, i) => ({ ...RUNS[i], ...during(cpu, 1) }));
    const old = runsOf(1000, 'R-GPU', 5).map((run) => ({ ...run, ...during(30) }));
    const busy = { ...RUNS[0], ...during(900, 90), problem: 'other programs were busy', attempt: 1 };
    const text = renderReport(exportData([busy, ...runs, ...old]), SCENES);
    assert.match(text, /\| Others, % of a core \| Others, % of the GPU \| Window server, % of the GPU \|\n/);
    assert.match(text, /\| P-GPU \| 5 \| 1 \| 0 \| 0 \| 60, at most 160 \| 1, at most 3 \| 4, at most 9 \|/);
    assert.match(text, /\| R-GPU \| 5 \| 0 \| 0 \| 0 \| 30, at most 60 \| – \| – \|/);
});

test('a trial says that it is one', () => {
    const trialOf = (options, calibration) => {
        const runs = RUNS.map((run) => ({ ...run, options: { ...OPTIONS, ...options } }));
        return renderReport(exportData(runs, { calibration }), SCENES);
    };
    assert.match(trialOf({ repetitions: 1 }), /Only a trial\*\*, because it was too short\./);
    assert.match(trialOf({ headless: true }), /because there was no window\./);
    assert.match(trialOf({}, null), /because this build was not calibrated\./);
    const checks = [{ ...CALIBRATION.checks[0], isRight: false }];
    assert.match(trialOf({}, { ...CALIBRATION, checks }), /because the calibration has found something wrong\./);
});

test('what hardly takes longer than a single sprite is not compared', () => {
    const textOf = (theirs, ours, runs = RUNS.slice(0, 20)) => {
        const calibration = { ...CALIBRATION, floor: { 'P-GPU': { frame: theirs, cpu: 9 }, 'R-GPU': { frame: ours, cpu: 9 } } };
        return renderReport(exportData(runs, { calibration }), SCENES);
    };
    assert.match(textOf(2.4, 2.4), /Of 4 comparisons, rpixi is faster in 2, slower in 2, and 0 show no significant difference\.\n/);
    const near = textOf(5.1, 9);
    assert.match(near, /\| 1000 \| 10\.0 \(10\.0–10\.0\) \| 5\.00 \(5\.00–5\.00\) \| near the limit of measuring, 5\.000 ms shorter \|/);
    assert.match(near, /Of 3 comparisons, rpixi is faster in 1, .*near the limit of measuring: 1, of which rpixi takes longer for 0\./);
    // If it is so for one side, it is certain which is faster.
    for (const one of [textOf(5.1, 4), textOf(3, 9)]) {
        assert.match(one, /\| 1000 \| 10\.0 \(10\.0–10\.0\) \| 5\.00 \(5\.00–5\.00\) \| \*\*5\.000 ms faster\*\* \|/);
        assert.match(one, /Of 4 comparisons, rpixi is faster in 2, slower in 2, and 0 show no significant difference\.\n/);
    }
});

test('what every frame costs rpixi does not hide that it is slower', () => {
    const textOf = (theirs, ours) => {
        const calibration = { ...CALIBRATION, floor: { 'P-GPU': { frame: 0.15, cpu: 0 }, 'R-GPU': { frame: 0.6, cpu: 0 } } };
        const runs = [...runsOf(1000, 'P-GPU', theirs), ...runsOf(1000, 'R-GPU', ours)];
        return renderReport(exportData(runs, { calibration }), SCENES);
    };
    // Both take less than twice as long as a single sprite takes them.
    const slower = textOf(0.28, 1.1);
    assert.match(slower, /\*\*0\.820 ms slower\*\*/);
    assert.match(slower, /Of 2 comparisons, rpixi is faster in 0, slower in 2,/);
    assert.match(slower, /\n- sprites\/moving\/1000, R-GPU, time per frame: 0\.820 ms more\n/);
    const near = textOf(0.2, 0.28);
    assert.match(near, /near the limit of measuring: 1, of which rpixi takes longer for 1\./);
    assert.match(near, /\n- sprites\/moving\/1000, R-GPU, time per frame: 0\.080 ms more, near the limit of measuring\n/);
});

test('the overview has what is slower without being counted, and for how many that are the same rpixi takes longer', () => {
    const calibrating = { name: 'fill', title: 'Filling', measures: 'Nothing.', isCalibration: true, variants: { layers: {} } };
    const own = (id, metric, list) => list.map((run) => ({ ...run, id, metric }));
    const changes = (list, changeMs) => list.map((run) => ({ ...run, result: { ...run.result, changeMs } }));
    const first = (group, ms) => own('start', 'start', runsOf(1, group, 1)).map((run, i) => ({ ...run, result: { firstFrameMs: ms + i } }));
    const runs = [
        ...changes(runsOf(1000, 'P-GPU', 10), 0.2), ...changes(runsOf(1000, 'R-GPU', 5), 0.6),
        ...changes(runsOf(1000, 'P-GL', 10), 0.2), ...changes(runsOf(1000, 'R-GL', 10.3), 0.2),
        ...own('fill/layers/200', 'time', [...runsOf(1, 'P-GL', 1), ...runsOf(1, 'R-GL', 2)]),
        ...first('P-GPU', 100), ...first('R-GPU', 300), ...first('P-GL', 300), ...first('R-GL', 100),
    ];
    const fingerprints = new Map(runs.map(({ id }) => [id, 'new']));
    const text = renderReport(exportAll({ runs, environment: ENVIRONMENT, calibration: { ...CALIBRATION, floor: {} }, fingerprints }), [...SCENES, calibrating]);
    assert.match(text, /Of 4 comparisons, rpixi is faster in 2, slower in 0, and 2 \(rpixi takes longer for 2\) show no significant difference\./);
    const [, listed] = text.split('Where it is slower: nowhere.\n\nNot counted above, but slower as well:\n\n');
    assert.deepEqual(listed.split('\n\n')[0].split('\n'), [
        '- sprites/moving/1000, R-GPU, changing the scene: 3.00×',
        '- First frame, R-GPU, from the start of the navigation: 2.96×',
        '- fill/layers/200, R-GL, main thread: 2.00×',
        '- fill/layers/200, R-GL, changing the scene: 2.00×',
        '- fill/layers/200, R-GL, time per frame: 2.00×',
    ]);
});

test('the overview tells what is not compared, and which scenes there are besides', () => {
    const others = [
        { name: 'sprites', title: 'Sprites', measures: 'Something.', variants: { moving: {}, static: {} } },
        { name: 'text', title: 'Text', measures: 'Letters.', variants: { all: {} }, missing: 'W4 (d)' },
        { name: 'fill', title: 'Filling', measures: 'Nothing.', isCalibration: true, variants: { layers: {} } },
    ];
    const text = renderReport(exportData(RUNS.slice(0, 25)), others);
    assert.match(text, /\nNot compared, because one side has no complete result: sprites\/moving\/2000 with R-GPU and P-GPU\.\n/);
    assert.match(text, /\n## Not measured\n\n- Sprites: static\n- Text: not written yet, W4 \(d\)\n\n/);
    const complete = renderReport(exportData(RUNS), SCENES);
    assert.doesNotMatch(complete, /Not compared|Not measured/);
});

test('the report has every calibration of the build', () => {
    const history = [
        { time: '2026-01-01T20:00:00.000Z', groups: ['P-GL'], problems: [{ group: 'P-GL', metric: 'time', problem: '2.60 instead of 2' }] },
        { time: '2026-01-01T20:30:00.000Z', groups: ['P-GL'], problems: [] },
    ];
    const text = renderReport(exportData(RUNS, { calibration: { ...CALIBRATION, history } }), SCENES);
    assert.match(text, /\n- 2026-01-01 20:00 UTC, P-GL: \*\*P-GL\*\*, time, 2\.60 instead of 2\n- 2026-01-01 20:30 UTC, P-GL: everything was right\n/);
});

test('the report says how many textures are in a batch', () => {
    const runs = RUNS.map((run) => ({ ...run, result: { ...run.result, texturesPerBatch: run.group === 'P-GL' ? 8 : 16 } }));
    assert.match(renderReport(exportData(runs), SCENES), /\n- Textures in a batch: P-GPU 16, P-GL 8, R-GPU 16, R-GL 16\n/);
    assert.doesNotMatch(renderReport(exportData(RUNS), SCENES), /Textures in a batch/);
});

test('times of the GPU are only listed, with what may change them', () => {
    const gpu = (group, ms) => runsOf(1000, group, 1, { more: { metric: 'gpu', result: { gpuUs: [[ms * 1000, 600]], passes: 1 } } });
    const idle = { ms: 8, factors: { 'P-GPU': 1.8, 'R-GPU': 1.5 } };
    const text = renderReport(exportData([...gpu('P-GPU', 4), ...gpu('R-GPU', 2)], { calibration: { ...CALIBRATION, idle } }), SCENES);
    assert.match(text, /\| Objects \| P-GPU \| R-GPU \| R-N \|\n.*\n\| 1000 \| 4\.00 \(4\.00–4\.00\), 1 pass \| 2\.00 \(2\.00–2\.00\), 1 pass \| – \|/);
    assert.doesNotMatch(text, /faster\*\*|slower\*\*|## Overview/);
    assert.match(text, /With 8 ms more between the frames, the GPU takes 1\.80 times as long with P-GPU, and 1\.50/);
});

test('the report has the calibration and what a single sprite takes', () => {
    const text = renderReport(exportData(RUNS), SCENES);
    assert.match(text, /\| twice as many \| P-GL \| 2 \| 2\.01 \| yes \| 2026-01-01 20:00 UTC \|/);
    const most = { ...CALIBRATION, checks: [{ ...CALIBRATION.checks[0], expected: undefined, most: 5 }] };
    assert.match(renderReport(exportData(RUNS, { calibration: most }), SCENES), /\| twice as many \| P-GL \| at most 5 \| 2\.01 \|/);
    assert.match(text, /\| Time per frame \| 0\.100 \|/);
    assert.doesNotMatch(text, /kept/);
});

test('the report marks what is only known from an earlier calibration', () => {
    const later = '2026-01-01T21:30:00.000Z';
    const [check] = CALIBRATION.checks;
    const checks = [check, { ...check, group: 'P-GPU', value: 1.98, time: later }];
    const problems = [{ group: 'P-GL', metric: 'time', problem: 'other programs were busy' }];
    const history = [...CALIBRATION.history, { time: later, groups: ['P-GL', 'P-GPU'], problems }];
    const text = renderReport(exportData(RUNS, { calibration: { ...CALIBRATION, checks, history } }), SCENES);
    assert.match(text, /\| P-GL \| 2 \| 2\.01 \| yes \| 2026-01-01 20:00 UTC, kept \|/);
    assert.match(text, /\| P-GPU \| 2 \| 1\.98 \| yes \| 2026-01-01 21:30 UTC \|/);
    assert.match(text, /\nWhat is kept is from an earlier calibration of this build/);
});

test('a calibration with another version of Chrome says nothing about the runs', () => {
    const calibration = { ...CALIBRATION, options: { ...OPTIONS, chrome: 'Chrome/2' } };
    const data = exportData(RUNS, { calibration });
    assert.equal(data.calibration, undefined);
    assert.match(renderReport(data, SCENES), /because this build was not calibrated\./);
});

test('pictures that differ are listed', () => {
    const picture = { ...RUNS[5], metric: 'picture', result: { problem: '3.00 % of the pixels differ' } };
    const text = renderReport(exportData([...RUNS, picture]), SCENES);
    assert.match(text, /- sprites\/moving\/1000 R-GPU: 3\.00 % of the pixels differ/);
});
