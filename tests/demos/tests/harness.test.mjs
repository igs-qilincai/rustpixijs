// Runs demos in Chrome, also with mistakes that have to be noticed. Needs the directory `reference`.

import assert from 'node:assert/strict';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { extname, join } from 'node:path';
import { after, before, test } from 'node:test';

import { Chrome } from '../../visual/driver/chrome.mjs';
import { capture, waitForDemo } from '../driver/capture.mjs';
import { compare, inkOf } from '../driver/compare.mjs';
import { findCopies } from '../driver/copies.mjs';
import { coverage } from '../driver/fonts.mjs';
import { inspect } from '../driver/inspect.mjs';
import { readManifest } from '../driver/inventory.mjs';
import { pageOf, rpixiPageOf } from '../driver/pages.mjs';
import { HERE, REFERENCE } from '../driver/paths.mjs';
import { serve } from '../driver/server.mjs';

const manifest = await readManifest();
const find = (id) => manifest.demo.find((demo) => demo.id === id);

async function run(demo, backend, options = {}) {
    let result;
    await capture(manifest, [{ demo, backend, ...options }], { ...options, onResult: (_, drawn) => (result = drawn) });
    return result;
}

/** Calls `use` with a new page and the address of a server. */
async function withPage(use, options) {
    const server = await serve(manifest, options);
    try {
        const chrome = await Chrome.launch();
        try {
            await use(await chrome.newPage(), server.url);
        } finally {
            await chrome.close();
        }
    } finally {
        await server.close();
    }
}

const problemsOf = async (demo, backend = 'webgl2', options) =>
    (await inspect(manifest, demo, await run(demo, backend, options))).join('\n');

/**
 * A stand-in for the web build of examples/demos: it draws with PixiJS. Of the demos in `swapped` it draws another one,
 * as a port with a mistake would.
 */
let rpixi;
const PORTED = ['sprite_transform_rotation', 'events_click', 'text_fill_gradient', 'assets_async'];
const SWAPPED = { assets_async: 'sprite_svg' };

before(async () => {
    rpixi = await mkdtemp(join(tmpdir(), 'rpixi-demos-'));
    await writeFile(join(rpixi, 'ported.json'), JSON.stringify(PORTED));
    const start = `<script>
        const request = new XMLHttpRequest();
        request.open('GET', '/demos.json', false);
        request.send();
        const query = new URLSearchParams(location.search);
        const id = ${JSON.stringify(SWAPPED)}[query.get('demo')] ?? query.get('demo');
        query.set('source', JSON.parse(request.responseText).demo.find((demo) => demo.id === id).source);
        history.replaceState(null, '', '/run.html?' + query);
    </script>`;
    const page = await readFile(join(HERE, 'page/run.html'), 'utf8');
    await writeFile(join(rpixi, 'index.html'), page.replace('<link', () => `${start}\n<link`));
});
after(() => rm(rpixi, { recursive: true, force: true }));

test('a demo that is right has no problems', async () => {
    for (const backend of ['webgpu', 'webgl2']) assert.equal(await problemsOf(find('events_click'), backend), '');
});

test('a demo that does not draw on a backend is noticed', async () => {
    assert.match(await problemsOf(find('filters_custom-shader_glsl'), 'webgpu'), /./);
    assert.match(await problemsOf(find('three_basic-integration'), 'webgpu'), /./);
    assert.match(await problemsOf(find('mesh_custom_shader_geometry'), 'webgpu', { verbatim: true }), /redeclaration/);
    assert.match(await problemsOf(find('filters_blur-legacy'), 'webgpu', { verbatim: true }), /No bind group set/);
});

test('what the list says wrongly is noticed', async () => {
    const wrong = (id, change) => problemsOf({ ...find(id), ...change });
    assert.match(await wrong('events_click', { assets: [] }), /it loads .*bunny\.png/);
    assert.match(await wrong('events_click', { size: [640, 360] }), /the canvas has 1280 × 720 pixels/);
    assert.match(await wrong('events_click', { input: [], shots: [1, 20] }), /step 20, canvas: the picture of step 1 would pass/);
    assert.match(await wrong('text_fill_gradient', { fonts: ['Roboto'] }), /it uses the fonts/);
    assert.match(await wrong('gsap_animation_basic', { gsap: '1 draw gsap' }), /the order of updates is "1 gsap draw"/);
    assert.match(await wrong('misc_screen-shot', { shots: [1, 60] }), /nothing is drawn in step 60/);
});

test('the clock, the random numbers and the input do not depend on real time', async () => {
    const [first, second] = await Promise.all([run(find('misc_slots'), 'webgl2'), run(find('misc_slots'), 'webgl2')]);
    assert.equal(first.shots.length, 5);
    assert.deepEqual(first.shots.map(({ hash }) => hash), second.shots.map(({ hash }) => hash));
    assert.equal(new Set(first.shots.map(({ hash }) => hash)).size, 5);
});

test('what PixiJS draws wrong on WebGPU is corrected in the pictures', async () => {
    for (const [id, step] of [['gsap_animation_basic', 60], ['container_blend-modes_comparison', 1]]) {
        const demo = { ...find(id), shots: [step] };
        const pictureOf = async (backend, options) => (await run(demo, backend, options)).shots[0];
        const expected = await pictureOf('webgl2', { nodes: true });
        assert.match(compare(expected, await pictureOf('webgpu', { isUncorrected: true })).failures.join('\n'), /pixels differ/, id);
        assert.deepEqual(compare(expected, await pictureOf('webgpu')).failures, [], id);
    }
});

test('what goes wrong while a demo runs is noticed, even if the page hides it', async () => {
    const mistakes = [
        ['webgpu', 'demoShell.view.renderer.gpu.device.destroy()', /the WebGPU device is lost/],
        ['webgpu', 'demoShell.view.renderer.gpu.device.createBuffer({ size: 4, usage: 0 })', /WebGPU: /],
        ['webgl2', `demoShell.view.renderer.gl.getExtension('WEBGL_lose_context').loseContext()`, /the WebGL context is lost/],
        ['webgl2', 'demoShell.view.renderer.gl.enable(1)', /WebGL: error 0x500/],
        ['webgl2', `void console.error('something failed')`, /something failed/],
        ['webgl2', '0', /^$/],
    ];
    await withPage(async (page, url) => {
        for (const [backend, mistake, expected] of mistakes) {
            await page.open(url + pageOf({ demo: find('events_click'), backend }));
            await page.evaluate(`(${waitForDemo})()`);
            await page.evaluate('demo.step(1)');
            await page.evaluate(`${mistake}, undefined`);
            await page.evaluate('new Promise((done) => demoShell.real.setTimeout(done, 100))');
            const { errors, backends } = await page.evaluate('demoWitness.finish()');
            assert.match(errors.join('\n'), expected, mistake);
            assert.deepEqual(backends, [backend]);
        }
    });
});

test('a page that uses another backend is noticed', async () => {
    const page = ({ demo, hasTexts }) => pageOf({ demo, hasTexts, backend: 'webgl2' });
    const { errors } = await run(find('events_click'), 'webgpu', { page });
    assert.match(errors.join('\n'), /it draws with webgl2 instead of webgpu/);
});

test('texts are found and left out, whatever draws them', async () => {
    for (const id of ['three_basic-integration', 'text_alignment', 'text_bitmap_web-font_loading']) {
        const { shots, errors } = await run(find(id), 'webgl2');
        assert.deepEqual(errors, [], id);
        assert.ok(shots[0].texts.length > 0, id);
        for (const text of shots[0].texts) assert.ok(inkOf(shots[0], text).amount > 0, id);
    }
});

test('a star is not hit where its mask hides it', async () => {
    const { shots } = await run(find('events_custom-hitarea'), 'webgl2');
    /** Within the part of the last star that shows. */
    const colorAt = (step) => {
        const { pixels, width } = shots.find((shot) => shot.step === step);
        return [...pixels.subarray((280 * width + 660) * 4, (280 * width + 661) * 4)];
    };
    const [white, hit, hidden] = [1, 70, 80].map(colorAt);
    assert.ok(hit[0] < white[0] / 2);
    assert.deepEqual(hidden, white);
});

test('nothing outside of this machine can be reached', () => withPage(async (page, url) => {
    await page.open(`${url}/demos.json`);
    const isReached = (address) => page.evaluate(`fetch('${address}', { mode: 'no-cors' }).then(() => true, () => false)`);
    assert.equal(await isReached('/demos.json'), true);
    assert.equal(await isReached('https://pixijs.com/'), false);
}));

test('the textures that Chrome makes of SVG files are handed on', async () => {
    const demo = { ...find('sprite_svg_custom-data'), shots: [1] };
    const { svgs, errors } = await run(demo, 'webgl2', { nodes: true });
    assert.deepEqual(errors, []);
    assert.deepEqual(svgs.map(({ file, resolution }) => [file, resolution]), [[demo.rasterized[0], 4]]);
    const [{ width, height, pixels }] = svgs;
    assert.equal(pixels.length, width * height * 4);
    assert.ok(pixels.some((value) => value > 0) && pixels.some((value) => value === 0));
    const problems = await problemsOf({ ...demo, rasterized: undefined }, 'webgl2', { nodes: true });
    assert.match(problems, /it rasterizes \S+tiger\.svg/);
});

test('only the performance measurement leaves Canvas 2D to Chrome', async () => {
    for (const measure of [false, true]) {
        await withPage(async (page, url) => {
            await page.open(url + pageOf({ demo: find('text_fill_gradient'), backend: 'webgl2', measure }));
            await page.evaluate(`(${waitForDemo})()`);
            const kinds = await page.evaluate(`[document.createElement('canvas'), new OffscreenCanvas(1, 1)].map(
                (canvas) => canvas.getContext('2d').getContextAttributes().willReadFrequently)`);
            assert.deepEqual(kinds, [!measure, !measure]);
            const areNative = await page.evaluate(`[CanvasRenderingContext2D, OffscreenCanvasRenderingContext2D].flatMap(
                ({ prototype }) => [prototype.fillText, prototype.strokeText].map((draw) => /native code/.test(draw)))`);
            assert.deepEqual(areNative, Array(4).fill(measure));
        });
    }
});

/** Runs in the page. Returns the pixels of one canvas per case. */
async function drawGlyphs(cases) {
    await Promise.all([...document.fonts].map((face) => face.load()));
    return cases.map(({ paint, draw = 'fillText', text = 'Mag', background, ...change }) => {
        // Chrome draws a transparent color twice where two glyphs overlap, which no demo does.
        const canvas = Object.assign(document.createElement('canvas'), { width: 200, height: 100 });
        const context = canvas.getContext('2d');
        if (background) {
            context.fillStyle = background;
            context.fillRect(0, 0, 200, 100);
        }
        context.scale(2, 2);
        Object.assign(context, { font: 'bold 32px Arial', letterSpacing: '6px', lineWidth: 6, ...change });
        const paints = {
            gradient: () => {
                const gradient = context.createLinearGradient(10, 0, 90, 0);
                gradient.addColorStop(0, '#ffffff');
                gradient.addColorStop(1, '#00ff99');
                return gradient;
            },
            pattern: () => {
                const tile = Object.assign(document.createElement('canvas'), { width: 8, height: 8 });
                tile.getContext('2d').fillStyle = '#ffee00';
                tile.getContext('2d').fillRect(0, 0, 8, 8);
                return context.createPattern(tile, 'repeat');
            },
        };
        context.fillStyle = context.strokeStyle = paints[paint]?.() ?? paint;
        context[draw](text, 5, 38);
        return [...context.getImageData(0, 0, 200, 100).data];
    });
}

test('the correction of glyphs only changes how thick they are', () => withPage(async (page, url) => {
    const cases = [
        { paint: '#010101' },
        { paint: 'rgba(0, 0, 0, 0.5)' },
        { paint: '#010101', draw: 'strokeText' },
        ...['#ffffff', '#1099bb', 'rgba(255, 255, 255, 0.5)', 'gradient', 'pattern'].flatMap((paint) => [
            { paint },
            { paint, draw: 'strokeText' },
        ]),
        { paint: '#ffcc00', globalAlpha: 0.5, background: '#336699' },
        { paint: '#804020', globalCompositeOperation: 'lighter', background: '#336699' },
        { paint: '#ffcc00', shadowColor: '#ff0000', shadowOffsetX: 20, shadowBlur: 4 },
        { paint: '#ffffff', text: '💚' },
    ];
    const black = ['fillText', 'strokeText'].map((draw) => ({ paint: '#000000', draw }));
    const drawWith = async (options) => {
        await page.open(url + pageOf({ demo: find('events_click'), backend: 'webgl2', ...options }));
        await page.evaluate(`(${waitForDemo})()`);
        return page.evaluate(`(${drawGlyphs})(${JSON.stringify([...black, ...cases])})`);
    };
    const [corrected, asChrome] = [await drawWith({}), await drawWith({ asChrome: true })];
    /** The largest difference among the pixels of which black text covers at least `cover`. */
    const differenceOf = (left, right, mask, cover) => {
        let largest = 0;
        for (let i = 0; i < left.length; i++) {
            const alpha = (i & ~3) + 3;
            if (mask[alpha] < cover) continue;
            const [a, b] = [left, right].map((pixels) => {
                return i === alpha ? pixels[i] : Math.round((pixels[i] * pixels[alpha]) / 255);
            });
            largest = Math.max(largest, Math.abs(a - b));
        }
        return largest;
    };
    const masks = { fillText: asChrome[0], strokeText: asChrome[1] };
    assert.ok(asChrome[0].filter((value, i) => i % 4 === 3 && value === 255).length > 1000);
    assert.deepEqual(corrected.slice(0, 2), asChrome.slice(0, 2));
    cases.forEach(({ paint, draw = 'fillText', text, background, shadowBlur }, i) => {
        const [is, was] = [corrected, asChrome].map((pictures) => pictures[i + 2]);
        const name = `${paint} ${draw} ${text ?? ''}`;
        const isDark = /^#01|\(0, 0, 0/.test(paint);
        assert.ok(differenceOf(is, was, masks[draw], isDark ? 0 : 255) <= (isDark ? 1 : 4), name);
        if (text) assert.deepEqual(is, was);
        if (!/^#/.test(paint) || text || background || shadowBlur) return;
        // As thick as those of black text.
        assert.ok(is.every((value, j) => j % 4 < 3 || Math.abs(value - masks[draw][j]) <= 1), name);
    });
}));

test('the number of copies goes down until both backends finish', async () => {
    // On WebGPU, 16 copies need more uniforms than PixiJS has room for.
    const { copies, failed } = await findCopies(manifest, find('gsap_physics'), 16);
    assert.equal(copies, 4);
    assert.deepEqual(failed.map(({ reason, ...rest }) => rest), [{ copies: 16, cell: 'p_gpu' }]);
    assert.match(failed[0].reason, /ubo batch got too big/);
});

test('copies fill a grid and only the first gets the input', async () => {
    const demo = find('events_click');
    const { shots, errors } = await run(demo, 'webgl2', { copies: 4 });
    assert.deepEqual(errors, []);
    const [start, end] = [shots[0], shots.at(-1)];
    /** Which quarters of the picture differ. */
    const changed = new Set();
    for (let i = 0; i < start.pixels.length; i++) {
        if (start.pixels[i] === end.pixels[i]) continue;
        const pixel = i >> 2;
        changed.add(2 * Math.floor((pixel / 1280) / 360) + Math.floor((pixel % 1280) / 640));
    }
    assert.deepEqual([...changed], [0]);
});

test('enlarged canvases react to the input as before', async () => {
    const demos = manifest.demo.filter(({ enlarge, input }) => enlarge === 'canvas' && input.length > 0);
    assert.equal(demos.length, 5);
    for (const demo of demos) {
        const last = async (input) => (await run({ ...demo, input }, 'webgl2', { copies: 4 })).shots.at(-1);
        const [withInput, without] = [await last(demo.input), await last([])];
        // The text of the textarea is not on the canvas.
        const isOnCanvas = demo.id !== 'dom-container_html_text-area';
        const look = (shot) => (isOnCanvas ? shot.hash : shot.page.hash);
        assert.notEqual(look(withInput), look(without), demo.id);
    }
    // The video fills the canvas once the button in the middle is hit.
    const video = await run(find('sprite_video_texture'), 'webgl2', { copies: 4 });
    const { pixels, width } = video.shots.at(-1);
    assert.ok(pixels.subarray((20 * width + 20) * 4, (20 * width + 23) * 4).some((value, i) => i % 4 < 3 && value > 0));
});

test('font files arrive as they are', async () => {
    const files = find('text_bitmap_web-font_loading').assets;
    const kinds = { '.ttf': 'font/ttf', '.otf': 'font/otf', '.woff': 'font/woff', '.woff2': 'font/woff2' };
    assert.deepEqual(files.map((file) => extname(file)).sort(), Object.keys(kinds).sort());
    const server = await serve(manifest);
    try {
        for (const file of files) {
            const response = await fetch(`${server.url}/reference/${file}`);
            assert.equal(response.headers.get('content-type'), kinds[extname(file)]);
            const original = await readFile(join(REFERENCE, file));
            assert.ok(original.equals(Buffer.from(await response.arrayBuffer())), file);
            // The check for missing characters can read them all.
            const has = coverage(original);
            assert.deepEqual(['A', 'z', '中'].map((character) => has(character.codePointAt(0))), [true, true, false], file);
        }
    } finally {
        await server.close();
    }
});

test('pictures of the rpixi page are compared', async () => {
    const drawn = {};
    for (const id of ['events_click', 'assets_async']) {
        const reference = await run(find(id), 'webgl2', { nodes: true });
        const candidate = await run(find(id), 'webgl2', { page: rpixiPageOf, rpixi });
        assert.deepEqual(candidate.errors, []);
        drawn[id] = reference.shots.flatMap((shot, i) => compare(shot, candidate.shots[i]).failures);
    }
    assert.deepEqual(drawn.events_click, []);
    assert.match(drawn.assets_async.join('\n'), /pixels differ/);
});

test('the viewer steps through both sides', () => withPage(async (page, url) => {
    const click = (id) => page.evaluate(`document.getElementById('${id}').click(), viewer.idle()`);
    const textOf = (id) => page.evaluate(`document.getElementById('${id}').textContent`);
    const choose = (id, name) =>
        page.evaluate(`{ const list = document.getElementById('${name}');
            list.value = '${id}'; list.dispatchEvent(new Event('change')); viewer.idle() }`);
    const isStarted = `new Promise((done) => {
        const wait = () => (globalThis.viewer ? done() : setTimeout(wait, 10));
        wait();
    })`;
    await page.open(`${url}/#sprite_transform_rotation`);
    await page.evaluate(`${isStarted}.then(() => viewer.idle())`);
    assert.match(await textOf('status'), /^step 1,/);
    await click('next');
    await click('compare');
    assert.match(await textOf('status'), /: 0 pixels differ, \d+ may\. Passed\.$/);

    await choose('assets_async', 'demo');
    await click('compare');
    assert.match(await textOf('status'), /^step 2,.*pixels differ in the block/);

    for (const [id, cell, title] of [
        ['mesh_custom_shader_geometry', 'r_gpu', 'PixiJS, WebGPU, patched'],
        ['mesh_custom_shader_geometry', 'r_gl', 'PixiJS, WebGL 2'],
        ['graphics_smooth-dash-line', 'r_gpu', 'PixiJS, WebGPU, patched and corrected'],
        ['mesh_shader-toy', 'r_gpu', 'PixiJS, WebGL 2'],
    ]) {
        await choose(cell, 'cell');
        await choose(id, 'demo');
        await click('step');
        assert.equal(await textOf('rpixi-message'), '未移植');
        assert.equal(await textOf('pixi-message'), '');
        assert.equal(await textOf('pixi-title'), title);
        assert.match(await textOf('status'), /^step 2,/);
    }
    assert.deepEqual(page.errors, []);
}, { rpixi }));
