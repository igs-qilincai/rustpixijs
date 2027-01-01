import assert from 'node:assert/strict';
import { test } from 'node:test';

import { comparePictures, compareTexts } from '../driver/pictures.mjs';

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

const block = { text: 'a', size: 20, lines: 2, width: 100, height: 50 };
const side = (...blocks) => ({ blocks, pixels: picture(), width: 100 });

test('texts have to be laid out alike, and their sizes may differ by 5 %', () => {
    const problemOf = (change) => compareTexts(side({ ...block, ...change }), side(block)).problem;
    assert.equal(problemOf({}), undefined);
    assert.equal(problemOf({ width: 104.9, height: 47.6 }), undefined);
    assert.match(problemOf({ width: 106 }), /sizes differ by 6\.0 %/);
    assert.match(problemOf({ height: 47 }), /sizes differ by 6\.0 %/);
    assert.match(problemOf({ text: 'b' }), /the text of text 0/);
    assert.match(problemOf({ size: 21 }), /the size of text 0/);
    assert.match(problemOf({ lines: 1 }), /the lines of text 0/);
});

test('texts that are missing, or that nobody can see, are refused', () => {
    assert.match(compareTexts(side(), side()).problem, /not as many/);
    assert.match(compareTexts(side(block), side(block, block)).problem, /not as many/);
    const { width, ...rest } = block;
    assert.match(compareTexts(side(rest), side(rest)).problem, /the width of text 0 is missing/);
    const plain = { ...side(block), pixels: new Uint8Array(40_000).fill(7) };
    assert.equal(compareTexts(plain, side(block)).problem, 'nothing is drawn');
    const short = { ...side(block), pixels: picture().subarray(400) };
    assert.match(compareTexts(short, side(block)).problem, /different sizes/);
});

test('texts have to be seen at the same places, even if their letters differ', () => {
    /** Bars of 2 by 12 pixels next to each other, like letters. */
    const drawn = (left, top, bars, strength = 255) => {
        const pixels = new Uint8Array(40_000);
        for (let i = 0; i < bars * 12; i++) {
            const start = (top + (i % 12)) * 100 + left + Math.floor(i / 12) * 4;
            pixels.fill(strength, start * 4, start * 4 + 8);
        }
        return { ...side(block), pixels };
    };
    const model = drawn(16, 18, 10);
    assert.equal(compareTexts(drawn(16, 18, 10, 200), model).problem, undefined);
    assert.equal(compareTexts(drawn(17, 18, 10), model).problem, undefined);
    assert.match(compareTexts(drawn(16, 50, 10), model).problem, /a square of 16 pixels differs by 96/);
    assert.match(compareTexts(drawn(16, 18, 5), model).problem, /a square of 16 pixels differs by 72/);
});

test('pictures of different sizes are refused', () => {
    assert.ok(comparePictures(picture(), picture().subarray(400)).problem);
    assert.ok(comparePictures(new Uint8Array(0), new Uint8Array(0)).problem);
});
