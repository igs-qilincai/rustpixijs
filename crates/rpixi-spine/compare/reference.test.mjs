import assert from 'node:assert/strict';
import { test } from 'node:test';

import { referenceShot } from './reference.mjs';
import { packShots, unpackShots } from './shots.mjs';

const identity = { a: 1, b: 0, c: 0, d: 1, tx: 0, ty: 0 };
const translated = { ...identity, tx: 4, ty: 4 };

function page() {
    const spine = { groupTransform: translated, getSlotObject: () => holder };
    const mask = { parent: spine, localTransform: identity, groupTransform: identity };
    const holder = { mask, groupTransform: translated };
    const draws = [];
    const render = (number = 0, change = () => {}) => referenceShot(spine, [{ slot: 0, size: 2 }], number, () => {
        const shot = {
            width: 8, height: 8, pixels: new Uint8ClampedArray(8 * 8 * 4),
            bones: [[1, 0, 0, 1, 0, 0]], points: new Float32Array(), slots: [],
        };
        if (draws.length) {
            mask.groupTransform = translated;
            shot.pixels[(8 * 4 + 4) * 4] = 32;
            change(shot);
        }
        draws.push(shot);
    }, () => draws.at(-1));
    return { spine, mask, holder, draws, render };
}

test('an ordinary first draw is used once, including without a mask or with an identity parent', () => {
    for (const kind of ['none', 'identity', 'ready']) {
        const { spine, mask, holder, draws, render } = page();
        if (kind === 'none') holder.mask = undefined;
        if (kind === 'identity') spine.groupTransform = identity;
        if (kind === 'ready') mask.groupTransform = translated;
        assert.equal(render(), draws[0]);
        assert.equal(draws.length, 1);
    }
});

test('a first identity mask redraw preserves both pictures and the diagnostic across transport', async () => {
    const { draws, render } = page();
    const shot = render();
    assert.equal(draws.length, 2);
    assert.equal(shot.maskTrace.changed, 1);
    assert.deepEqual(shot.maskTrace.masks[0].first, [1, 0, 0, 1, 0, 0]);
    assert.deepEqual(shot.maskTrace.masks[0].redraw, [1, 0, 0, 1, 4, 4]);
    assert.equal(shot.firstPixels, draws[0].pixels);
    assert.equal(shot.pixels, draws[1].pixels);
    const bytes = new Uint8Array(await packShots([draws[0], shot]).arrayBuffer());
    assert.deepEqual(unpackShots(bytes), [draws[0], shot]);
    assert.throws(() => unpackShots(bytes.subarray(0, -1)), /incomplete/);
    assert.throws(() => packShots([{ ...shot, firstPixels: undefined }]), /missing/);
});

test('a later mismatch or a different first transform is never retried', () => {
    for (const kind of ['later', 'other', 'nonfinite', 'local', 'parent']) {
        const { mask, draws, render } = page();
        if (kind === 'other') mask.groupTransform = { ...identity, tx: 1 };
        if (kind === 'nonfinite') mask.groupTransform = { ...identity, a: NaN };
        if (kind === 'local') mask.localTransform = translated;
        if (kind === 'parent') mask.parent = {};
        assert.throws(() => render(kind === 'later' ? 1 : 0), /reference/);
        assert.equal(draws.length, 1);
    }
});

test('redrawing cannot excuse a stale mask, a changed pose or unrelated pixels', () => {
    const { mask, render } = page();
    assert.throws(() => render(0, () => { mask.groupTransform = identity; }), /acquire/);
    assert.throws(() => page().render(0, (shot) => { shot.bones[0][4]++; }), /pose changed/);
    assert.throws(() => page().render(0, (shot) => { shot.pixels[0]++; }), /outside/);
});
