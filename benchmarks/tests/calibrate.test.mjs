import assert from 'node:assert/strict';
import { test } from 'node:test';

import { problemOf } from '../driver/calibrate.mjs';

const TIME = '2026-01-01T20:00:00Z';
const LATER = Date.parse('2026-01-01T22:00:00Z');
const check = (metric, group, isRight) => ({ metric, group, isRight, name: 'twice as many', value: isRight ? 2 : 2.6, expected: 2 });
const CALIBRATION = {
    fingerprint: 'new',
    time: TIME,
    checks: [check('time', 'P-GL', true), check('time', 'P-GL', false), check('time', 'P-GPU', true), check('gpu', 'P-GPU', false)],
};

test('only what was right in a calibration of this build is measured', () => {
    assert.equal(problemOf(CALIBRATION, 'new', 'time', 'P-GPU', LATER), undefined);
    assert.match(problemOf(CALIBRATION, 'new', 'time', 'P-GL', LATER), /failed: twice as many, 2\.60 instead of 2/);
    assert.match(problemOf(CALIBRATION, 'new', 'gpu', 'P-GPU', LATER), /failed/);
    assert.match(problemOf(CALIBRATION, 'new', 'time', 'R-GL', LATER), /not calibrated/);
    assert.match(problemOf(CALIBRATION, 'newer', 'time', 'P-GPU', LATER), /not calibrated/);
    assert.match(problemOf(undefined, 'new', 'time', 'P-GPU', LATER), /not calibrated/);
});

test('a calibration does not last until the next day', () => {
    assert.match(problemOf(CALIBRATION, 'new', 'time', 'P-GPU', Date.parse('2026-01-02T09:00:00Z')), /too old/);
});
