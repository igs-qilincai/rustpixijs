import assert from 'node:assert/strict';
import test from 'node:test';

import { runWorkers, workerCount } from './workers.mjs';

test('--workers needs a positive integer', () => {
    for (const value of ['', '0', '-1', '1.5', 'NaN', 'Infinity', 'abc', '9007199254740992']) {
        assert.throws(() => workerCount(value), /--workers/);
    }
    assert.equal(workerCount('3'), 3);
});

test('each skeleton is compared once with at most one worker per skeleton', async () => {
    let opened = 0;
    let closed = 0;
    const create = () => ({ open: () => opened++, close: () => closed++ });
    const all = await runWorkers([1, 2], 30, create, (_, shots) => ({ shots }));
    assert.deepEqual(all.map(({ shots }) => shots).sort(), [1, 2]);
    assert.equal(opened, 2);
    assert.equal(closed, opened);
});

test('a partial startup failure closes every worker and stops the queue', async () => {
    const closed = [];
    let starts = 0;
    const create = () => {
        const index = starts++;
        return {
            async open() {
                if (index === 0) throw new Error('page failed');
            },
            async close() {
                await new Promise((resolve) => setImmediate(resolve));
                closed.push(index);
            },
        };
    };
    const queue = [1, 2, 3];
    await assert.rejects(runWorkers(queue, 2, create, assert.fail), /page failed/);
    assert.deepEqual(closed.sort(), [0, 1]);
    assert.deepEqual(queue, [1, 2, 3]);
});

test('missing jobs and empty comparisons both fail', async () => {
    const create = () => ({ open() {}, close() {} });
    await assert.rejects(runWorkers([1], 0, create, assert.fail), /compared 0 of 1/);
    await assert.rejects(runWorkers([1], 1, create, () => ({ shots: 0 })), /no shots/);
});
