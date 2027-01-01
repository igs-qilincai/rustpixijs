import assert from 'node:assert/strict';
import { test } from 'node:test';

import { comparePictures } from '../driver/pictures.mjs';

/** 100 by 100 pixels, of which the first ones are changed by `amount`. */
function picture(changed = 0, amount = 0) {
    const pixels = new Uint8Array(40_000).fill(100);
    // So that it is not plain.
    pixels.fill(200, 39_000);
    for (let i = 0; i < changed; i++) pixels[i * 4] += amount;
    return pixels;
}

test('equal pictures are accepted', () => {
    assert.deepEqual(comparePictures(picture(), picture()), { share: 0, worst: 0 });
});

test('small differences of any number of pixels are accepted', () => {
    assert.deepEqual(comparePictures(picture(), picture(5000, 4)), { share: 0, worst: 4 });
});

test('0.6 % of the pixels may differ by more', () => {
    assert.equal(comparePictures(picture(), picture(60, 5)).problem, undefined);
    assert.equal(comparePictures(picture(), picture(61, 5)).problem, '0.61 % of the pixels differ');
});

test('a scene can ask for equal pictures', () => {
    assert.equal(comparePictures(picture(), picture(1, 5)).problem, undefined);
    assert.equal(comparePictures(picture(), picture(1, 5), 0).problem, '0.01 % of the pixels differ');
    assert.equal(comparePictures(picture(), picture(5000, 4), 0).problem, undefined);
});

test('pictures of one color are refused, even if they are equal', () => {
    const plain = new Uint8Array(400).fill(7);
    assert.equal(comparePictures(plain, plain).problem, 'nothing is drawn');
});

test('pictures of different sizes are refused', () => {
    assert.ok(comparePictures(picture(), picture().subarray(400)).problem);
    assert.ok(comparePictures(new Uint8Array(0), new Uint8Array(0)).problem);
});
