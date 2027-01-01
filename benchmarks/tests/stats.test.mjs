import assert from 'node:assert/strict';
import { test } from 'node:test';

import {
    CLOCK_MS,
    compare,
    expectedOf,
    geometricMean,
    meanOf,
    median,
    medianOf,
    merge,
    objectsWithin,
    quantile,
    quantileOf,
    summarize,
    waitingShare,
} from '../driver/stats.mjs';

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
    const clock = { clockMs: CLOCK_MS };
    assert.equal(compare(around(0.005), around(0.015), clock).verdict, 'same');
    assert.equal(compare(around(0.1), around(0.12), clock).verdict, 'same');
    const result = compare(around(0.005), around(0.04), clock);
    assert.equal(result.verdict, 'faster');
    assert.equal(result.ratio, undefined);
    assert.ok(Math.abs(result.difference - 0.035) < 1e-9);
    assert.ok(compare(around(0.06), around(0.1), clock).ratio);
});

test('the mean of many frames is more precise than the clock', () => {
    assert.equal(compare(around(0.1), around(0.12)).verdict, 'faster');
    assert.equal(compare(around(0.005), around(0.04)).ratio, 8);
});

test('a CPU gap of exactly 20 µs is within the clock in either order', () => {
    const clock = { clockMs: CLOCK_MS };
    const short = around(350 / 1000);
    const limit = around(370 / 1000);
    const above = around(medianOf([[370, 1], [371, 1]]) / 1000);
    assert.equal(compare(short, limit, clock).verdict, 'same');
    assert.equal(compare(limit, short, clock).verdict, 'same');
    assert.equal(compare(short, limit).verdict, 'faster');
    assert.equal(compare(short, above, clock).verdict, 'faster');
    assert.equal(compare(above, short, clock).verdict, 'slower');
    assert.equal(compare(short, around(0.370000000001), clock).verdict, 'faster');
});

test('exactly 5 % counts as a difference in either order', () => {
    for (const rule of [{}, { clockMs: CLOCK_MS }]) {
        assert.equal(compare(around(0.8), around(0.84), rule).verdict, 'faster');
        assert.equal(compare(around(0.84), around(0.8), rule).verdict, 'slower');
        assert.equal(compare(around(0.8), around(0.839999999999), rule).verdict, 'same');
    }
});

test('quantiles of counted times are those of all of them', () => {
    const counted = [[5, 3], [10, 1], [20, 4], [90, 1]];
    const all = counted.flatMap(([time, count]) => new Array(count).fill(time));
    for (const share of [0, 0.1, 0.4, 0.5, 0.95, 0.99, 1]) assert.equal(quantileOf(counted, share), quantile(all, share));
    assert.equal(medianOf([]), undefined);
    assert.equal(quantileOf(merge([counted, [[7, 2], [90, 9]]]), 0.5), median([...all, 7, 7, ...new Array(9).fill(90)]));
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

test('the mean has the few frames that take much longer', () => {
    assert.equal(meanOf([[100, 9], [1100, 1]]), 200);
});

test('a main thread that takes clearly longer than its process works has waited', () => {
    assert.equal(waitingShare(4, 2), 0.5);
    assert.equal(waitingShare(10, 8), 0.2);
    assert.equal(waitingShare(0.35, 0.28), 0.2);
    assert.equal(waitingShare(0.35, 0.280000000001), undefined);
    assert.equal(waitingShare(10, 8.001), undefined);
    // The process also does other things, so it usually uses more.
    for (const [thread, ofProcess] of [[4, 5], [4, 3.5], [0.04, 0.01]]) assert.equal(waitingShare(thread, ofProcess), undefined);
});

test('a check says what it asks for', () => {
    assert.deepEqual([{ expected: 2, tolerance: 0.1 }, { most: 5 }].map(expectedOf), ['2', 'at most 5']);
});
