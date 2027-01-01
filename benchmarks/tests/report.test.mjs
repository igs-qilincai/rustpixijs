import assert from 'node:assert/strict';
import { test } from 'node:test';

import { exportData as exportAll, renderReport } from '../driver/report.mjs';
import { FULL } from '../driver/session.mjs';

const OPTIONS = { ...FULL, headless: false, chrome: 'Chrome/1', pixi: '8.24.0' };
const BUILD = { commit: 'abc', hasChanges: false, rustc: 'rustc 1', wasmOpt: '-Oz', hasSimd: false };
const ENVIRONMENT = { processor: 'Some', cores: 8, memoryGb: 16, system: 'macOS 1', build: BUILD };
const CALIBRATION = {
    checks: [{ metric: 'time', name: 'twice as many', group: 'P-GL', value: 2.01, expected: 2, isRight: true }],
    floor: { 'P-GL': { frame: 0.1, cpu: 0.05 } },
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
        result: { frameMs: frameMs + i / 1000, cpuUs: CPU(frameMs), changeMs: frameMs / 4 },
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

test('the time of the processor is not the time per frame, and has quantiles of its own', () => {
    const text = renderReport(exportData(RUNS), SCENES);
    const [, cpu] = text.split('Time of the processor per frame in ms:');
    assert.match(cpu, /\| 1000 \| 5\.00 \(5\.00–5\.00\) \| 2\.50 \(2\.50–2\.50\) \|/);
    const [, changes] = text.split('Of this, for changing the scene');
    assert.match(changes, /\| 1000 \| 2\.50 \(2\.50–2\.50\) \| 1\.25/);
    const [, quantiles] = text.split('95 and 99 % of all frames');
    assert.match(quantiles, /\| 1000 \| 20\.0 \/ 30\.0 \| 8\.00 \/ 12\.0 \|/);
});

test('the step of the clock hides differences between single frames, but not between the means of many', () => {
    const text = renderReport(exportData([...runsOf(1000, 'P-GPU', 0.11), ...runsOf(1000, 'R-GPU', 0.1)]), SCENES);
    const [, time, cpu] = text.split(/(?=Time (?:per frame|of the processor per frame) in ms)/);
    assert.match(time, /\| 1000 \| .* \| \*\*1\.10× faster\*\* \|/);
    assert.match(cpu, /\| 1000 \| .* \| no significant difference \|/);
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
    assert.match(text, /\| R-GPU \| 10 \| 5 \| 0 \| 0 \|/);
    assert.match(text, /- sprites\/moving\/1000 R-GPU time #1, attempt 1: 70\.0 ms, busy/);
    assert.equal(data.disturbed[0].result.frameMs, 70);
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
    const textOf = (frame, ours = frame) => {
        const calibration = { ...CALIBRATION, floor: { 'P-GPU': { frame, cpu: 0.01 }, 'R-GPU': { frame: ours, cpu: 0.01 } } };
        return renderReport(exportData(RUNS.slice(0, 20), { calibration }), SCENES);
    };
    assert.match(textOf(2.4), /Of 4 comparisons, rpixi is faster in 2, slower in 2,/);
    const near = textOf(5.1);
    assert.match(near, /\| 1000 \| 10\.0 \(10\.0–10\.0\) \| 5\.00 \(5\.00–5\.00\) \| near the limit of measuring \|/);
    assert.match(near, /Of 3 comparisons, rpixi is faster in 1, .* 1 more are near the limit/);
    // Otherwise it would hide that the other side is slower.
    const one = textOf(5.1, 0.1);
    assert.match(one, /\| 1000 \| 10\.0 \(10\.0–10\.0\) \| 5\.00 \(5\.00–5\.00\) \| \*\*5\.000 ms faster\*\* \|/);
    assert.match(one, /Of 4 comparisons, rpixi is faster in 2, slower in 2,/);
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
    assert.match(text, /\| twice as many \| P-GL \| 2 \| 2\.01 \| yes \|/);
    assert.match(text, /\| Time per frame \| 0\.100 \|/);
});

test('pictures that differ are listed', () => {
    const picture = { ...RUNS[5], metric: 'picture', result: { problem: '3.00 % of the pixels differ' } };
    const text = renderReport(exportData([...RUNS, picture]), SCENES);
    assert.match(text, /- sprites\/moving\/1000 R-GPU: 3\.00 % of the pixels differ/);
});
