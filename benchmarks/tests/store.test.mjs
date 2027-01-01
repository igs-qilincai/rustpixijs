import assert from 'node:assert/strict';
import { appendFileSync, mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { hostname, tmpdir, userInfo } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';

import { Store, assertPublic } from '../driver/store.mjs';

const RUN = { id: 'a/b/1', group: 'P-GL', metric: 'time', repetition: 1, fingerprint: 'f', options: { frames: 1 } };

function withFile(use) {
    const directory = mkdtempSync(join(tmpdir(), 'rpixi-store-'));
    try {
        use(join(directory, 'some/runs.jsonl'));
    } finally {
        rmSync(directory, { recursive: true });
    }
}

test('what is done is known again', () =>
    withFile((file) => {
        new Store(file).add({ ...RUN, result: { frameMs: 3 } });
        const store = new Store(file);
        assert.equal(store.find(RUN).result.frameMs, 3);
        for (const change of [{ repetition: 2 }, { fingerprint: 'g' }, { options: { frames: 2 } }, { group: 'R-GL' }]) {
            assert.equal(store.find({ ...RUN, ...change }), undefined, JSON.stringify(change));
        }
    }));

test('what was disturbed is kept, but not done', () =>
    withFile((file) => {
        new Store(file).add({ ...RUN, problem: 'busy' });
        const store = new Store(file);
        assert.equal(store.find(RUN), undefined);
        assert.equal(store.runs.length, 1);
    }));

test('a line that was cut off is dropped', () =>
    withFile((file) => {
        new Store(file).add(RUN);
        appendFileSync(file, '{"id":"a/b/2","gro');
        const store = new Store(file);
        assert.equal(store.runs.length, 1);
        store.add({ ...RUN, repetition: 2 });
        assert.equal(readFileSync(file, 'utf8').trim().split('\n').length, 2);
        assert.equal(new Store(file).runs.length, 2);
    }));

test('data that tells whose machine it is from is not written', () => {
    const secrets = { 'the name of the user': 'Somebody', short: 'ab' };
    assert.throws(() => assertPublic('"of somebody"', secrets), /name of the user/);
    assertPublic('{"id":"ab"}', secrets);
    if (userInfo().username.length >= 3) assert.throws(() => assertPublic(`x ${userInfo().username} y`));
    if (hostname().length >= 3) assert.throws(() => assertPublic(hostname()));
    withFile((file) => {
        const store = new Store(file);
        assert.throws(() => store.add({ ...RUN, problem: import.meta.dirname }), /contains/);
        assert.equal(store.runs.length, 0);
    });
});
