import assert from 'node:assert/strict';
import { test } from 'node:test';

import { compare, geometricMean, median, objectsWithin, quantile, summarize } from '../driver/stats.mjs';

const around = (middle, spread = 0) => summarize([middle - spread, middle, middle + spread]);

test('quantiles are between the values', () => {
    assert.equal(median([3, 1, 2]), 2);
    assert.equal(median([4, 1, 2, 3]), 2.5);
    assert.equal(quantile([0, 10], 0.95), 9.5);
    assert.equal(quantile([7], 0.99), 7);
    assert.equal(median([]), undefined);
});

test('a comparison needs a gap of 5 % and ranges that do not overlap', () => {
    assert.equal(compare(around(10), around(20)).verdict, 'faster');
    assert.equal(compare(around(20), around(10)).verdict, 'slower');
    assert.equal(compare(around(10), around(20)).ratio, 2);
    assert.equal(compare(around(100), around(104)).verdict, 'same');
    assert.equal(compare(around(104), around(100)).verdict, 'same');
    assert.equal(compare(around(100), around(106)).verdict, 'faster');
    assert.equal(compare(around(106), around(100)).verdict, 'slower');
    assert.equal(compare(around(10, 3), around(15, 3)).verdict, 'same');
    assert.equal(compare(around(10, 1), around(15, 1)).verdict, 'faster');
});

test('the clock of browsers is too coarse for the ratio of very short times', () => {
    assert.equal(compare(around(0.005), around(0.015)).verdict, 'same');
    const result = compare(around(0.005), around(0.04));
    assert.equal(result.verdict, 'faster');
    assert.equal(result.ratio, undefined);
    assert.ok(Math.abs(result.difference - 0.035) < 1e-9);
});

test('the number of objects at 60 frames per second is between two measured ones', () => {
    assert.deepEqual(objectsWithin([[1000, 10], [2000, 20]], 15), { count: 1500 });
    assert.deepEqual(objectsWithin([[4000, 40], [1000, 10], [2000, 20]], 30), { count: 3000 });
    assert.deepEqual(objectsWithin([[1000, 10], [2000, 15]], 16), { above: 2000 });
    assert.deepEqual(objectsWithin([[1000, 20], [2000, 25]], 16), { below: 1000 });
    assert.equal(objectsWithin([]), undefined);
});

test('the geometric mean treats twice and half as fast the same', () => {
    assert.ok(Math.abs(geometricMean([2, 0.5]) - 1) < 1e-12);
});
