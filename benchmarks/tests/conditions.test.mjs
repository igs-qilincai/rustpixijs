import assert from 'node:assert/strict';
import { test } from 'node:test';

import { isBusy, parseSize, parseTop, problemsOf } from '../driver/conditions.mjs';

test('lines of top are understood', () => {
    const line = '1234*  1200 35.6 Some Program Name';
    assert.deepEqual(parseTop(line), { group: '1200', cpu: 35.6, command: 'Some Program Name' });
    assert.equal(parseTop('PID    PGRP %CPU COMMAND'), undefined);
    assert.equal(parseTop('Load Avg: 1.2, 1.3, 1.4'), undefined);
});

test('much use, or any compiler, disturbs', () => {
    const quiet = { cpu: 60, command: 'editor' };
    assert.equal(isBusy([quiet, quiet]), false);
    assert.equal(isBusy([quiet, quiet, quiet, quiet, quiet]), true);
    assert.equal(isBusy([{ cpu: 6, command: 'rustc' }]), true);
    assert.equal(isBusy([{ cpu: 1, command: 'rustc' }]), false);
});

test('sizes are understood', () => {
    assert.equal(parseSize('880K  '), 880 * 1024);
    assert.equal(parseSize('12M+'), 12 * 1024 ** 2);
    assert.equal(parseSize('1.5G-'), 1.5 * 1024 ** 3);
    assert.equal(parseSize('MEM'), undefined);
});

test('what disturbs a measurement is found', () => {
    const good = { isOnPower: true, isLowPower: false, thermal: 'nominal', isLocked: false };
    assert.deepEqual(problemsOf(good), []);
    assert.deepEqual(problemsOf({}), []);
    for (const change of [{ isOnPower: false }, { isLowPower: true }, { thermal: 'serious' }, { isLocked: true }]) {
        assert.equal(problemsOf({ ...good, ...change }).length, 1, JSON.stringify(change));
    }
    assert.deepEqual(problemsOf({ ...good, isLocked: true }, { headless: true }), []);
});
