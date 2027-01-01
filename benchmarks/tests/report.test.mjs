import assert from 'node:assert/strict';
import { test } from 'node:test';

import { exportData, renderReport } from '../driver/report.mjs';
import { FULL } from '../driver/session.mjs';

const OPTIONS = { ...FULL, headless: false, chrome: 'Chrome/1', pixi: '8.24.0' };
const ENVIRONMENT = { processor: 'Some', cores: 8, memoryGb: 16, system: 'macOS 1', commit: 'abc', rustc: 'rustc 1', build: {} };
const SCENES = [{ name: 'sprites', title: 'Sprites', measures: 'Something.', variants: { moving: {} } }];

function runsOf(count, group, frameMs, { fingerprint = 'new', more = {} } = {}) {
    return [0, 1, 2, 3, 4].map((i) => ({
        id: `sprites/moving/${count}`,
        group,
        metric: 'time',
        repetition: i + 1,
        fingerprint,
        options: OPTIONS,
        result: { frameMs: frameMs + i / 1000, cpuUs: [frameMs * 500, frameMs * 500, frameMs * 1000] },
        ...more,
    }));
}

const RUNS = [
    ...runsOf(1000, 'P-GPU', 10),
    ...runsOf(1000, 'R-GPU', 5),
    ...runsOf(1000, 'P-GL', 4),
    ...runsOf(1000, 'R-GL', 8),
    ...runsOf(2000, 'P-GPU', 20),
    ...runsOf(2000, 'R-GPU', 10),
];

test('the report has the medians, what they mean, and where rpixi is slower', () => {
    const text = renderReport(exportData(RUNS, ENVIRONMENT), SCENES);
    assert.match(text, /\| 1000 \| 10\.0 \(10\.0–10\.0\) \| 5\.00 \(5\.00–5\.00\) \| \*\*2\.00× faster\*\* \|/);
    assert.match(text, /\*\*2\.00× slower\*\*/);
    assert.match(text, /- sprites\/moving\/1000, R-GL, time per frame: 2\.00×/);
    assert.match(text, /P-GPU 1,66\d, .*R-GPU more than 2,000/);
    assert.doesNotMatch(text, /Only a trial/);
});

test('what was measured with an older build is left out', () => {
    const old = runsOf(1000, 'R-GPU', 50, { fingerprint: 'old' });
    const data = exportData([...old, ...RUNS], ENVIRONMENT);
    assert.equal(data.runs.length, RUNS.length);
    assert.doesNotMatch(renderReport(data, SCENES), /50\.0/);
});

test('what was disturbed is only counted', () => {
    const disturbed = runsOf(1000, 'R-GPU', 70, { more: { problem: 'busy' } });
    const data = exportData([...disturbed, ...RUNS], ENVIRONMENT);
    const text = renderReport(data, SCENES);
    assert.match(text, /5 measurements were disturbed/);
    assert.doesNotMatch(text, /70\.0/);
});

test('a trial says that it is one', () => {
    const runs = RUNS.map((run) => ({ ...run, options: { ...OPTIONS, repetitions: 1 } }));
    assert.match(renderReport(exportData(runs, ENVIRONMENT), SCENES), /Only a trial/);
});

test('pictures that differ are listed', () => {
    const picture = { ...RUNS[5], metric: 'picture', result: { problem: '3.00 % of the pixels differ' } };
    const text = renderReport(exportData([...RUNS, picture], ENVIRONMENT), SCENES);
    assert.match(text, /- sprites\/moving\/1000 R-GPU: 3\.00 % of the pixels differ/);
});
