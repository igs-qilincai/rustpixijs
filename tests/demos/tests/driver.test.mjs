// Tests of the parts that need neither a browser nor the directory `reference`.

import assert from 'node:assert/strict';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';

import { compare, impostors, inkOf, referencesOf } from '../driver/compare.mjs';
import { applyPatch } from '../driver/patches.mjs';
import { decodePng, encodePng } from '../driver/png.mjs';
import { directoryOf, judge, pixiBuild, store } from '../driver/results.mjs';
import { packRuns, unpackRuns } from '../driver/runs.mjs';
import { remoteFile } from '../driver/server.mjs';
import { parseToml } from '../driver/toml.mjs';

const [WIDTH, HEIGHT] = [320, 200];
const BACKGROUND = [16, 153, 187, 255];

/** A picture with rectangles `[x, y, width, height, color]`. */
function paint(rectangles) {
    const pixels = new Uint8ClampedArray(WIDTH * HEIGHT * 4);
    for (const [x, y, width, height, color] of [[0, 0, WIDTH, HEIGHT, BACKGROUND], ...rectangles]) {
        for (let row = y; row < y + height; row++) {
            for (let column = x; column < x + width; column++) pixels.set(color, (row * WIDTH + column) * 4);
        }
    }
    return pixels;
}

/** A shot without texts, in which each rectangle is a node. */
function draw(rectangles) {
    const nodes = rectangles.map(([x, y, width, height], i) => ({
        name: `node ${i}`,
        runs: Array.from({ length: height }, (_, row) => [(y + row) * WIDTH + x, width]).flat(),
    }));
    const pixels = paint(rectangles);
    return { width: WIDTH, height: HEIGHT, background: BACKGROUND, texts: [], nodes, pixels, plain: pixels };
}

const failuresOf = (...shots) => compare(...shots).failures.join('\n');
const RED = [255, 0, 0, 255];
const WHITE = [255, 255, 255, 255];
const BOX = [40, 40, 100, 100, RED];

test('pictures within the tolerance pass', () => {
    assert.equal(failuresOf(draw([BOX]), draw([BOX])), '');
    assert.equal(failuresOf(draw([BOX]), draw([[40, 40, 100, 100, [251, 4, 4, 255]]])), '');
    // 60 of 10,000 pixels are 0.6 %.
    assert.equal(failuresOf(draw([BOX]), draw([BOX, [40, 40, 60, 1, BACKGROUND]])), '');
});

test('the color of a pixel without any opacity does not matter', () => {
    const shot = (color) => draw([BOX, [200, 0, 50, 50, color]]);
    assert.equal(failuresOf(shot([255, 0, 0, 0]), shot([0, 255, 0, 0])), '');
    assert.match(failuresOf(shot([255, 0, 0, 0]), shot([255, 0, 0, 9])), /2500 pixels differ/);
});

test('pictures beyond the tolerance fail', () => {
    assert.match(failuresOf(draw([BOX]), draw([[40, 40, 100, 100, [250, 0, 0, 255]]])), /10000 pixels differ, 60 may/);
    assert.match(failuresOf(draw([BOX]), draw([BOX, [40, 40, 61, 1, BACKGROUND]])), /61 pixels differ, 60 may/);
    assert.match(failuresOf(draw([BOX]), draw([])), /the picture has only one color/);
    assert.match(failuresOf(draw([BOX]), { ...draw([BOX]), width: 200, height: 320 }), /size is 200×320/);
    assert.match(failuresOf(draw([BOX]), { ...draw([BOX]), plain: undefined }), /the picture without texts is missing/);
});

test('with two references, everything between them passes', () => {
    const box = (red) => draw([[40, 40, 100, 100, [red, 0, 0, 255]]]);
    for (const red of [96, 100, 130, 160, 164]) assert.equal(failuresOf(box(160), box(red), box(100)), '');
    for (const red of [95, 165]) assert.match(failuresOf(box(160), box(red), box(100)), /10000 pixels differ/);
    assert.match(failuresOf(box(160), box(130)), /10000 pixels differ/);
});

test('an object that is missing fails, however small', () => {
    // 256 pixels are fewer than 0.6 % of the content, and lie in four blocks.
    const [large, small] = [[0, 0, 320, 160, RED], [104, 168, 16, 16, RED]];
    const withSmall = draw([large, small]);
    const { failures, differing, allowed } = compare(withSmall, draw([large]));
    assert.ok(differing < allowed);
    assert.deepEqual(new Set(failures), new Set([
        '256 of the 256 pixels of node 1 differ',
        'without texts: 256 of the 256 pixels of node 1 differ',
    ]));
    // Half of it may differ.
    assert.equal(failuresOf(withSmall, draw([large, [104, 168, 16, 8, RED]])), '');
    assert.match(failuresOf(withSmall, draw([large, [104, 168, 16, 7, RED]])), /144 of the 256 pixels of node 1 differ/);
});

test('nodes of a few pixels are checked together', () => {
    const large = [0, 0, 320, 160, RED];
    const dots = Array.from({ length: 6 }, (_, i) => [10 + i * 40, 180, 3, 3, RED]);
    assert.match(failuresOf(draw([large, ...dots]), draw([large])), /54 of the 54 pixels of the smallest nodes differ/);
    assert.equal(failuresOf(draw([large, ...dots]), draw([large, ...dots.slice(3)])), '');
});

test('an object that is too much fails, also where blocks meet', () => {
    const large = [0, 0, 320, 160, RED];
    for (const [x, y] of [[96, 160], [112, 165], [120, 168]]) {
        const { failures, differing, allowed } = compare(draw([large]), draw([large, [x, y, 17, 17, WHITE]]));
        assert.ok(differing <= allowed);
        assert.match(failures.join('\n'), /^289 pixels differ in the block at/m, `${x}, ${y}`);
    }
});

const LABEL = {
    kind: 'Text',
    text: 'Score',
    font: 'Arial 400 normal',
    size: 20,
    lines: 1,
    fill: '#ffffffff',
    stroke: null,
    shadow: null,
    tags: null,
    alpha: 1,
    tint: '#ffffff',
    bounds: [60, 60, 60, 20],
    padding: 0,
};

/** Ten letters on a box, as lines of growing height. `edge` is how much of a pixel the edges of a line cover. */
function lettersWith(edge, color = WHITE) {
    const side = color.map((value, c) => Math.round(RED[c] + (value - RED[c]) * edge));
    return Array.from({ length: 10 }, (_, i) => {
        const [x, height] = [61 + i * 6, 7 + i];
        return [[x, 62, 1, height, side], [x + 1, 62, 2, height, color], [x + 3, 62, 1, height, side]];
    }).flat();
}
const LETTERS = lettersWith(0.5);

/** A box with a text on it. */
function drawText({ letters = LETTERS, behind = [BOX], ...change } = {}) {
    const shot = draw(behind);
    return { ...shot, pixels: paint([...behind, ...letters]), texts: [{ ...LABEL, ...change }] };
}

test('texts are compared by their properties', () => {
    const wrong = (change) => failuresOf(drawText(), drawText(change));
    assert.equal(wrong({}), '');
    assert.match(wrong({ text: 'Scope' }), /text is "Scope", not "Score"/);
    assert.match(wrong({ font: 'Arial 700 normal' }), /font is "Arial 700 normal", not "Arial 400 normal"/);
    assert.match(wrong({ size: 21 }), /size is 21, not 20/);
    assert.match(wrong({ lines: 2 }), /lines is 2, not 1/);
    assert.match(wrong({ fill: '#000000ff' }), /fill is "#000000ff"/);
    assert.match(wrong({ alpha: 0.9 }), /alpha is 0\.9, not 1/);
    assert.match(wrong({ tint: '#fffffe' }), /tint is "#fffffe"/);
    assert.match(wrong({ stroke: { paint: '#000000ff', width: 1 } }), /stroke is {.*}, not null/);
    assert.match(wrong({ shadow: { blur: 1 } }), /shadow is /);
    assert.match(wrong({ tags: { bold: { size: 21 } } }), /tags is /);
    assert.match(wrong({ bounds: [63, 60, 60, 20] }), /x is 63, not 60/);
    assert.match(wrong({ bounds: [60, 60, 64, 20] }), /width is 64, not 60/);
    assert.match(failuresOf(drawText(), { ...drawText(), texts: [] }), /is missing/);
    assert.match(failuresOf({ ...drawText(), texts: [] }, drawText()), /is not in PixiJS/);
    // Numbers of another type, and what has no value.
    assert.equal(wrong({ alpha: 1.0000001, stroke: undefined, padding: undefined }), '');
});

test('font weights may have the names that CSS has for them', () => {
    const wrong = (expected, font) => failuresOf(drawText({ font: expected }), drawText({ font }));
    const same = [['normal', '400'], ['bold', '700'], ['lighter', '100'], ['bolder', '700'], ['bold', 'bolder']];
    for (const [a, b] of same) {
        assert.equal(wrong(`Arial, sans-serif ${a} italic`, `Arial, sans-serif ${b} italic`), '');
        assert.equal(wrong(`Arial ${b} normal`, `Arial ${a} normal`), '');
    }
    const different = [
        ['Arial lighter normal', 'Arial 400 normal'],
        ['Arial lighter normal', 'Arial normal normal'],
        ['Arial lighter normal', 'Arial 300 normal'],
        ['Arial bold normal', 'Arial 600 normal'],
        ['Arial bold normal', 'Arial 800 normal'],
        ['Arial normal normal', 'Arial 500 normal'],
        // Only the weight has other names.
        ['Arial 400 normal', 'Arial 400 400'],
        ['Arial lighter normal', 'Arial 100 italic'],
        ['Arial bold 400 normal', 'Arial 700 400 normal'],
        ['bold 400 normal', '700 400 normal'],
    ];
    for (const [a, b] of different) {
        assert.ok(wrong(a, b).includes(`font is "${b}", not "${a}"`), `${b} passes for ${a}`);
        assert.ok(wrong(b, a).includes(`font is "${a}", not "${b}"`), `${a} passes for ${b}`);
    }
    // The styles of tags are written alike by both sides.
    const tags = (fontWeight) => drawText({ tags: { b: { fontWeight } } });
    assert.match(failuresOf(tags('bold'), tags('700')), /tags is /);
    assert.match(failuresOf(drawText({ text: 'bold 400' }), drawText({ text: '700 400' })), /text is /);
});

test('gradients and patterns are compared as a whole', () => {
    const gradient = {
        gradient: 'linear',
        space: 'local',
        from: [0, 0],
        to: [0, 1],
        stops: [[0, '#ffffffff'], [1, '#00ff99ff']],
    };
    const wrong = (fill, change) => failuresOf(drawText({ fill }), drawText({ fill: { ...fill, ...change } }));
    assert.equal(wrong(gradient, { to: [1e-7, 1] }), '');
    assert.match(wrong(gradient, { to: [1, 0] }), /fill is /);
    assert.match(wrong(gradient, { stops: [[0, '#ffffffff'], [0.9, '#00ff99ff']] }), /fill is /);
    assert.match(wrong(gradient, { stops: gradient.stops.slice(1) }), /fill is /);
    const pattern = { pattern: [16, 16], transform: [1, 0, 0, 1, 0, 0] };
    assert.equal(wrong(pattern, {}), '');
    assert.match(wrong(pattern, { transform: [2, 0, 0, 1, 0, 0] }), /fill is /);
});

test('texts are compared by their ink', () => {
    const wrong = (letters) => failuresOf(drawText(), drawText({ letters }));
    // A little less ink at a slightly different place, as another rasterizer has it.
    assert.equal(wrong(lettersWith(0.3).map(([x, ...rest]) => [x + 1, ...rest])), '');
    assert.match(wrong([]), /has 0 % of the ink/);
    // Red letters on red add nothing.
    assert.match(wrong(lettersWith(0.5, RED)), /has 0 % of the ink/);
    // Darker, and with another hue.
    assert.equal(wrong(lettersWith(0.5, [255, 225, 225, 255])), '');
    assert.match(wrong(lettersWith(0.5, [255, 214, 214, 255])), /its color is 255 214 214 255, not/);
    assert.match(wrong(lettersWith(0.5, [255, 255, 240, 255])), /its hue is off by 8/);
    const { amount, color, change } = inkOf(drawText({ letters: LETTERS.filter(([, , width]) => width === 2) }), LABEL);
    assert.deepEqual([amount, color, change], [2 * 115 * 255, WHITE, [0, 255, 255, 0]]);
});

test('the hue of a text says nothing if it covers several colors', () => {
    const letters = lettersWith(0.5, [255, 255, 240, 255]);
    const over = (blue) => {
        const behind = [BOX, [90, 40, 50, 100, [255, 0, blue, 255]]];
        return failuresOf(drawText({ behind }), drawText({ behind, letters }));
    };
    assert.match(over(32), /its hue is off by/);
    assert.equal(over(33), '');
});

test('texts are compared by the shape of their letters', () => {
    const wrong = (letters) => failuresOf(drawText(), drawText({ letters }));
    assert.match(wrong(LETTERS.slice(0, -3)), /14 % of the ink is elsewhere/);
    const mirrored = LETTERS.map(([x, y, width, ...rest]) => [181 - x - width, y, width, ...rest]);
    const failures = wrong(mirrored);
    assert.match(failures, /% of the ink is elsewhere/);
    assert.doesNotMatch(failures, /its color|has \d+ %/);
});

test('filters extend the area of a text, but only as far as those of PixiJS', () => {
    const glow = [58, 54, 64, 3, WHITE];
    const withGlow = (change) => drawText({ letters: [...LETTERS, glow], ...change });
    assert.match(failuresOf(drawText(), withGlow()), /192 pixels differ, 50 may/);
    assert.match(failuresOf(drawText(), withGlow({ padding: 8 })), /192 pixels differ, 50 may/);
    assert.doesNotMatch(failuresOf(drawText({ padding: 8 }), withGlow()), /pixels differ/);
});

test('what is behind a text shows in the picture without it', () => {
    const badge = [58, 58, 64, 24, [0, 0, 128, 255]];
    const expected = drawText({ behind: [BOX, badge] });
    const failures = failuresOf(expected, { ...expected, plain: paint([BOX]) });
    assert.match(failures, /without texts: 1536 of the 1536 pixels of node 1 differ/);
});

test('pictures with known mistakes do not pass', () => {
    const shot = drawText();
    const wrong = impostors(shot);
    assert.deepEqual(wrong.map(([what]) => what), [
        'an empty picture',
        'the picture without its texts',
        'a picture with noise instead of the texts',
        'a picture with mirrored texts',
        'a picture without what is behind the texts',
    ]);
    for (const [what, picture] of wrong) assert.notEqual(failuresOf(shot, picture), '', what);
    assert.deepEqual(impostors(draw([BOX])).map(([what]) => what), ['an empty picture']);
});

test('a canvas may only be empty without its texts if that of PixiJS is', () => {
    const onlyText = drawText({ behind: [] });
    assert.equal(failuresOf(onlyText, onlyText), '');
    assert.match(failuresOf(drawText(), { ...drawText(), plain: paint([]) }), /without texts: it has only one color/);
});

const DEMO = { id: 'events_click', p_gpu: 'run', p_gl: 'run', shots: [1, 2] };

test('each cell is compared with the right pictures', () => {
    const pairs = (demo) => ['r_gpu', 'r_gl', 'r_n'].map((cell) => referencesOf(demo, cell).join('+')).join(' ');
    assert.equal(pairs(DEMO), 'p_gpu p_gl+p_gpu p_gpu');
    assert.equal(pairs({ ...DEMO, wrong_on_webgpu: 'shadow' }), 'p_gpu p_gl+p_gpu p_gpu');
    assert.equal(pairs({ ...DEMO, p_gpu: 'unsupported' }), 'p_gl p_gl p_gl');
});

test('pictures of PixiJS are out of date if anything changes but the number of copies', async () => {
    const page = await mkdtemp(join(tmpdir(), 'rpixi-demos-'));
    try {
        await writeFile(join(page, 'runner.js'), 'step();');
        const manifest = { patch: [{ file: 'a.ts' }], font: [{ families: ['Arial'] }] };
        // If this is another value, all pictures of PixiJS have to be drawn again.
        assert.equal(await pixiBuild(manifest, DEMO, page), '39466d86b0af7a92');
        const enlarged = { ...DEMO, copies: 16, light: true, copies_failed: [{ copies: 64 }] };
        assert.equal(await pixiBuild(manifest, enlarged, page), '39466d86b0af7a92');
        assert.notEqual(await pixiBuild(manifest, { ...DEMO, shots: [1] }, page), '39466d86b0af7a92');
        await writeFile(join(page, 'runner.js'), 'other();');
        assert.notEqual(await pixiBuild(manifest, DEMO, page), '39466d86b0af7a92');
    } finally {
        await rm(page, { recursive: true });
    }
});

test('a run that went wrong fails, even with the right pictures', async () => {
    const output = await mkdtemp(join(tmpdir(), 'rpixi-results-'));
    const shots = [draw([BOX]), draw([[50, 50, 100, 100, RED]])].map((shot, i) => ({ ...shot, step: i + 1 }));
    const pathOf = (cell) => directoryOf(cell, DEMO, { output });
    const right = { shots, errors: [], build: 'a' };
    const problemsWith = async (cell, change = {}) => {
        const backends = [{ r_gpu: 'webgpu', r_gl: 'webgl2', r_n: 'metal' }[cell]];
        const drawn = shots.map(({ nodes, ...shot }) => shot);
        await store(pathOf(cell), { ...right, build: 'b', backends, shots: drawn, ...change });
        const builds = { pixi: 'a', rpixi: 'b', desktop: 'b' };
        const { verdict, problems } = await judge(DEMO, cell, { builds, output });
        assert.equal(verdict, problems.length > 0 ? 'failed' : 'passed');
        return problems.join('\n');
    };
    try {
        await assert.rejects(problemsWith('r_gpu'), /there are no pictures of PixiJS/);
        await store(pathOf('p_gpu'), { ...right, backends: ['webgpu'] });
        await store(pathOf('p_gl'), { ...right, backends: ['webgl2'] });
        for (const cell of ['r_gpu', 'r_gl', 'r_n']) assert.equal(await problemsWith(cell), '');
        const { verdict } = await judge({ ...DEMO, p_gpu: 'unsupported' }, 'r_gl', { builds: { pixi: 'a', rpixi: 'b' }, output });
        assert.equal(verdict, 'passed');

        assert.match(await problemsWith('r_gpu', { errors: ['the WebGPU device is lost'] }), /device is lost/);
        assert.match(await problemsWith('r_gpu', { backends: ['webgl2'] }), /drawn with webgl2, not webgpu/);
        assert.match(await problemsWith('r_gpu', { backends: [] }), /drawn with , not webgpu/);
        assert.match(await problemsWith('r_n', { backends: ['webgpu'] }), /drawn with webgpu, not metal/);
        assert.match(await problemsWith('r_gpu', { build: 'c' }), /drawn by another build/);
        assert.match(await problemsWith('r_n', { build: 'c' }), /drawn by another build/);
        assert.match(await problemsWith('r_n', { build: undefined }), /does not name the build/);
        assert.match(await problemsWith('r_gpu', { shots: shots.slice(1) }), /step 1: \S+ is missing/);
        assert.match(await problemsWith('r_gpu', { shots: [...shots].reverse().map((shot, i) => ({ ...shot, step: i + 1 })) }), /pixels differ/);

        await problemsWith('r_gpu');
        const judged = async () => (await judge(DEMO, 'r_gpu', { builds: { pixi: 'a', rpixi: 'b' }, output })).problems.join('\n');
        for (const name of ['1.png', '1-plain.png', '1.json', 'result.json']) {
            const path = join(pathOf('r_gpu'), name);
            const content = await readFile(path);
            await rm(path);
            assert.match(await judged(), /is missing|cannot be read/, name);
            await writeFile(path, content);
        }
        assert.equal(await judged(), '');
        await writeFile(join(pathOf('r_gpu'), '1.png'), 'nothing');
        assert.match(await judged(), /step 1: /);
        await problemsWith('r_gpu');
        await rm(join(pathOf('p_gpu'), '2-nodes.bin'));
        assert.match(await judged(), /2-nodes\.bin is missing/);
        await store(pathOf('p_gpu'), { ...right, backends: ['webgpu'], errors: ['a file is missing'] });
        assert.match(await judged(), /PixiJS, p_gpu: a file is missing/);
    } finally {
        await rm(output, { recursive: true, force: true });
    }
});

test('the desktop screenshot needs the canvas and the PNG preview with and without texts', async () => {
    const output = await mkdtemp(join(tmpdir(), 'rpixi-results-'));
    const demo = { ...DEMO, id: 'misc_screen-shot', page: true, r_n: 'adapted', shots: [61] };
    const canvas = drawText();
    const page = drawText({ behind: [BOX, [200, 20, 80, 80, WHITE]] });
    const shot = { ...canvas, page, step: 61, place: [0, 0, 1] };
    const run = { shots: [shot], errors: [], build: 'a' };
    const pathOf = (cell) => directoryOf(cell, demo, { output });
    const problems = async () => {
        const builds = { pixi: 'a', desktop: 'a' };
        return (await judge(demo, 'r_n', { builds, output })).problems.join('\n');
    };
    const check = async (change) => {
        await store(pathOf('r_n'), { ...run, backends: ['metal'], shots: [{ ...shot, ...change }] });
        return problems();
    };
    try {
        await store(pathOf('p_gpu'), { ...run, backends: ['webgpu'] });
        assert.equal(await check({}), '');
        assert.match(await check({ page: canvas }), /page: 6400 pixels differ/);
        assert.match(await check({ page: { ...page, plain: canvas.plain } }), /page: without texts: 6400 pixels differ/);
        assert.match(await check({ page: { ...page, pixels: page.plain } }), /page: text 0/);
        assert.match(await check({ pixels: page.pixels }), /canvas: 6400 pixels differ/);
        assert.match(await check({ page: undefined }), /61-page\.png is missing/);
        assert.equal(await check({}), '');
        await rm(join(pathOf('r_n'), '61-page-plain.png'));
        assert.match(await problems(), /61-page-plain\.png is missing/);
    } finally {
        await rm(output, { recursive: true, force: true });
    }
});

test('the desktop has to draw SVG files with the textures of Chrome', async () => {
    const output = await mkdtemp(join(tmpdir(), 'rpixi-results-'));
    const demo = { ...DEMO, rasterized: ['a/tiger.svg'], shots: [1] };
    const texture = (color) => ({ file: 'a/tiger.svg', width: 2, height: 1, resolution: 1, pixels: new Uint8ClampedArray([...color, ...color]) });
    const run = { shots: [{ ...draw([BOX]), step: 1 }], errors: [], build: 'a' };
    const pathOf = (cell) => directoryOf(cell, demo, { output });
    const problemsWith = async (svgs, cell = 'r_n') => {
        await store(pathOf(cell), { ...run, backends: [cell === 'r_n' ? 'metal' : 'webgpu'], svgs });
        return (await judge(demo, cell, { builds: { pixi: 'a', rpixi: 'a' }, output })).problems.join('\n');
    };
    try {
        await store(pathOf('p_gpu'), { ...run, backends: ['webgpu'], svgs: [texture(RED)] });
        assert.deepEqual(decodePng(await readFile(join(pathOf('p_gpu'), 'tiger.svg.png'))).pixels, texture(RED).pixels);
        assert.equal(await problemsWith([texture(RED)]), '');
        assert.match(await problemsWith([texture(WHITE)]), /does not draw a\/tiger\.svg as Chrome rasterized it/);
        assert.match(await problemsWith(undefined), /does not draw a\/tiger\.svg as Chrome rasterized it/);
        // In the browser it is Chrome that rasterizes.
        assert.equal(await problemsWith(undefined, 'r_gpu'), '');
        await store(pathOf('p_gpu'), { ...run, backends: ['webgpu'] });
        assert.match(await problemsWith([texture(RED)]), /PixiJS has no texture of an SVG file/);
    } finally {
        await rm(output, { recursive: true, force: true });
    }
});

test('sets of pixels survive the packing', () => {
    const lists = [[1, 2, 10, 5], [], [7, 1]];
    assert.deepEqual(unpackRuns(packRuns(lists)).map((runs) => [...runs]), lists);
});

test('patches replace text only as often as expected', () => {
    const patch = (count) => ({ file: 'a.wgsl', replace: [{ from: 'dust.u', to: 'motes.$&', count }] });
    assert.equal(applyPatch(patch(2), 'dust.u dust.u dustAccum'), 'motes.$& motes.$& dustAccum');
    assert.throws(() => applyPatch(patch(1), 'dust.u dust.u'), /2 times instead of 1/);
    assert.throws(() => applyPatch(patch(1), ''), /0 times instead of 1/);
});

test('PNG files keep the pixels', () => {
    const [width, height, pixels] = [WIDTH, HEIGHT, paint([BOX, [0, 0, 5, 5, [1, 2, 3, 4]]])];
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
