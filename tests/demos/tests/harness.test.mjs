// Runs demos in Chrome, also with mistakes that have to be noticed. Needs the directory `reference`.

import assert from 'node:assert/strict';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, before, test } from 'node:test';

import { Chrome } from '../../visual/driver/chrome.mjs';
import { capture } from '../driver/capture.mjs';
import { compare } from '../driver/compare.mjs';
import { inspect } from '../driver/inspect.mjs';
import { readManifest } from '../driver/inventory.mjs';
import { rpixiPageOf } from '../driver/pages.mjs';
import { HERE, REFERENCE } from '../driver/paths.mjs';
import { serve } from '../driver/server.mjs';

const manifest = await readManifest();
const find = (id) => manifest.demo.find((demo) => demo.id === id);

async function run(demo, backend, options = {}) {
    let result;
    await capture(manifest, [{ demo, backend, ...options }], { ...options, onResult: (_, drawn) => (result = drawn) });
    return result;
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
    assert.match(await wrong('events_click', { input: [], shots: [1, 20] }), /the canvas of step 1 would pass/);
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

test('fonts look the same after the conversion', async () => {
    const files = manifest.demo.flatMap(({ assets }) => assets).filter((file) => /\.woff2?$/.test(file));
    assert.ok(files.length >= 2);
    const server = await serve(manifest);
    const chrome = await Chrome.launch();
    try {
        const page = await chrome.newPage();
        await page.open(`${server.url}/demos.json`);
        for (const file of new Set(files)) {
            const original = (await readFile(join(REFERENCE, file))).toString('base64');
            const url = JSON.stringify(`/reference/${file}`);
            const isEqual = await page.evaluate(`(${drawsTheSame})(${url}, "${original}")`);
            assert.ok(isEqual, file);
        }
    } finally {
        await chrome.close();
        await server.close();
    }
});

/** Runs in the page. */
async function drawsTheSame(url, original) {
    const bytes = Uint8Array.from(atob(original), (character) => character.charCodeAt(0));
    const pictures = [];
    for (const [name, source] of [['converted', `url(${url})`], ['original', bytes]]) {
        const face = await new FontFace(name, source).load();
        document.fonts.add(face);
        const context = new OffscreenCanvas(900, 120).getContext('2d', { willReadFrequently: true });
        context.font = `40px ${name}`;
        context.fillText('The quick brown fox jumps 0123456789', 5, 50);
        context.fillText('OVER THE LAZY DOG & more: AV To', 5, 105);
        pictures.push(context.getImageData(0, 0, 900, 120).data);
    }
    const [a, b] = pictures;
    return a.some((value) => value > 0) && a.every((value, i) => value === b[i]);
}

test('pictures of the rpixi page are compared', async () => {
    const drawn = {};
    for (const id of ['events_click', 'assets_async']) {
        const reference = await run(find(id), 'webgl2');
        const candidate = await run(find(id), 'webgl2', { page: rpixiPageOf, rpixi });
        assert.deepEqual(candidate.errors, []);
        drawn[id] = reference.shots.flatMap((shot, i) => compare(shot, candidate.shots[i]).failures);
    }
    assert.deepEqual(drawn.events_click, []);
    assert.match(drawn.assets_async.join('\n'), /pixels differ/);
});

test('the viewer steps through both sides', async () => {
    const server = await serve(manifest, { rpixi });
    const chrome = await Chrome.launch();
    const page = await chrome.newPage();
    const click = (id) => page.evaluate(`document.getElementById('${id}').click(), viewer.idle()`);
    const textOf = (id) => page.evaluate(`document.getElementById('${id}').textContent`);
    const choose = (id, name) =>
        page.evaluate(`{ const list = document.getElementById('${name}');
            list.value = '${id}'; list.dispatchEvent(new Event('change')); viewer.idle() }`);
    const isStarted = `new Promise((done) => {
        const wait = () => (globalThis.viewer ? done() : setTimeout(wait, 10));
        wait();
    })`;
    try {
        await page.open(`${server.url}/#sprite_transform_rotation`);
        await page.evaluate(`${isStarted}.then(() => viewer.idle())`);
        assert.match(await textOf('status'), /^step 1,/);
        await click('next');
        await click('compare');
        assert.match(await textOf('status'), /: 0 pixels differ, \d+ may\. Passed\.$/);

        await choose('assets_async', 'demo');
        await click('compare');
        assert.match(await textOf('status'), /^step 2,.*pixels differ in the block/);

        for (const cell of ['r_gpu', 'r_gl']) {
            await choose(cell, 'cell');
            await choose('graphics_smooth-dash-line', 'demo');
            await click('step');
            assert.equal(await textOf('rpixi-message'), '未移植');
            assert.equal(await textOf('pixi-message'), '');
            const title = cell === 'r_gpu' ? 'PixiJS, WebGPU, patched for WebGPU' : 'PixiJS, WebGL 2';
            assert.equal(await textOf('pixi-title'), title);
            assert.match(await textOf('status'), /^step 2,/);
        }
        assert.deepEqual(page.errors, []);
    } finally {
        await chrome.close();
        await server.close();
    }
});
