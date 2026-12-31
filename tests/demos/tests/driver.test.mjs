// Tests of the parts that need neither a browser nor the directory `reference`.

import assert from 'node:assert/strict';
import { test } from 'node:test';

import { blank, compare } from '../driver/compare.mjs';
import { applyPatch } from '../driver/patches.mjs';
import { decodePng, encodePng } from '../driver/png.mjs';
import { remoteFile } from '../driver/server.mjs';
import { parseToml } from '../driver/toml.mjs';

const BACKGROUND = [16, 153, 187, 255];

/** A picture with rectangles `[x, y, width, height, color]`. */
function draw(rectangles, texts = []) {
    const shot = { ...blank({ width: 320, height: 200, background: BACKGROUND }), background: BACKGROUND, texts };
    for (const [x, y, width, height, color] of rectangles) {
        for (let row = y; row < y + height; row++) {
            for (let column = x; column < x + width; column++) shot.pixels.set(color, (row * shot.width + column) * 4);
        }
    }
    return shot;
}

const failuresOf = (a, b) => compare(a, b).failures.join('\n');
const RED = [255, 0, 0, 255];
const BOX = [40, 40, 100, 100, RED];

test('pictures within the tolerance pass', () => {
    assert.equal(failuresOf(draw([BOX]), draw([BOX])), '');
    assert.equal(failuresOf(draw([BOX]), draw([[40, 40, 100, 100, [251, 4, 4, 255]]])), '');
    // 60 of 10,000 pixels are 0.6 %.
    assert.equal(failuresOf(draw([BOX]), draw([BOX, [40, 40, 60, 1, BACKGROUND]])), '');
    // Without any opacity the color does not matter.
    assert.equal(failuresOf(draw([[0, 0, 50, 50, [255, 0, 0, 0]]]), draw([[0, 0, 50, 50, [0, 255, 0, 0]]])), '');
});

test('pictures beyond the tolerance fail', () => {
    assert.match(failuresOf(draw([BOX]), draw([[40, 40, 100, 100, [250, 0, 0, 255]]])), /10000 pixels differ, 60 may/);
    assert.match(failuresOf(draw([BOX]), draw([BOX, [40, 40, 61, 1, BACKGROUND]])), /61 pixels differ, 60 may/);
    assert.match(failuresOf(draw([BOX]), blank(draw([BOX]))), /10000 pixels differ/);
    assert.match(failuresOf(draw([BOX]), { ...draw([BOX]), width: 200, height: 320 }), /size is 200×320/);
});

test('a small object that is missing fails', () => {
    const large = [0, 0, 320, 160, RED];
    // 272 pixels are fewer than 0.6 % of the content, but more than a quarter of a block.
    const small = [96, 160, 17, 16, RED];
    const { failures, differing, allowed } = compare(draw([large, small]), draw([large]));
    assert.ok(differing < allowed);
    assert.deepEqual(failures, ['272 pixels differ in the block at 96,160']);
});

test('texts are compared by their properties and coverage', () => {
    const label = { kind: 'Text', text: 'Score', size: 20, lines: 1, color: '#ffffffff', bounds: [40, 40, 100, 100] };
    const shot = (change = {}, rectangle = BOX) => draw([rectangle], [{ ...label, ...change }]);
    // The same amount of ink at another place, as another rasterizer produces it.
    assert.equal(failuresOf(shot({}, [40, 40, 50, 100, RED]), shot({}, [41, 40, 50, 100, RED])), '');
    assert.match(failuresOf(shot(), shot({ text: 'Scope' })), /text is Scope, not Score/);
    assert.match(failuresOf(shot(), shot({ size: 21 })), /size is 21, not 20/);
    assert.match(failuresOf(shot(), shot({ color: '#000000ff' })), /color is/);
    assert.match(failuresOf(shot(), shot({ bounds: [43, 40, 100, 100] })), /x is 43, not 40/);
    assert.match(failuresOf(shot(), shot({ bounds: [40, 40, 106, 100] })), /width is 106, not 100/);
    assert.match(failuresOf(shot(), shot({}, [40, 40, 70, 100, RED])), /covers 7000 pixels, not 10000/);
    assert.match(failuresOf(shot(), draw([BOX])), /is missing/);
    assert.match(failuresOf(draw([BOX]), shot()), /is not in PixiJS/);
});

test('patches replace text only as often as expected', () => {
    const patch = (count) => ({ file: 'a.wgsl', replace: [{ from: 'dust.u', to: 'motes.$&', count }] });
    assert.equal(applyPatch(patch(2), 'dust.u dust.u dustAccum'), 'motes.$& motes.$& dustAccum');
    assert.throws(() => applyPatch(patch(1), 'dust.u dust.u'), /2 times instead of 1/);
    assert.throws(() => applyPatch(patch(1), ''), /0 times instead of 1/);
});

test('PNG files keep the pixels', () => {
    const { width, height, pixels } = draw([BOX, [0, 0, 5, 5, [1, 2, 3, 4]]]);
    assert.deepEqual(decodePng(encodePng({ width, height, pixels })), { width, height, pixels });
});

test('addresses of other hosts lead to local files', () => {
    assert.equal(remoteFile('https://pixijs.com/assets/bunny.png?x=1'), 'pixijs/examples/assets/bunny.png');
    assert.equal(remoteFile('https://pixijs.com/assets/standard/bg-3.png'), 'pixijs-site/static/assets/standard/bg-3.png');
    assert.equal(remoteFile('https://example.com/bunny.png'), null);
});

test('the reader of TOML refuses what it does not understand', () => {
    const text = 'a = 1\n[[demo]]\nid = "x" # comment\nshots = [1, 2]\ninput = [\n    { step = 1, on = true },\n]\n';
    assert.deepEqual(parseToml(text), { a: 1, demo: [{ id: 'x', shots: [1, 2], input: [{ step: 1, on: true }] }] });
    for (const wrong of ['a = ', 'a = "x', 'a = 1\na = 2', 'a = [1', 'a', 'a = 1 2', '[a\n']) {
        assert.throws(() => parseToml(wrong), undefined, wrong);
    }
});
