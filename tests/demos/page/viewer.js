// Shows a demo with PixiJS and with rpixi next to each other and steps through both at the same time. The input script
// of the demo runs on both sides.

import { compare, referencesOf } from '/driver/compare.mjs';
import { pageOf, rpixiPageOf } from '/driver/pages.mjs';

const $ = (id) => document.getElementById(id);
const manifest = await (await fetch('/demos.json')).json();
/** Demos that the rpixi build contains. There is none until the first one is ported. */
const ported = await fetch('/rpixi/ported.json').then((r) => (r.ok ? r.json() : []), () => []);

let sides = [];
let step = 0;
let isPlaying = false;
/** Changes with every restart, so that what still runs for the old demo notices. */
let round = 0;

const backendOf = (cell) => (cell.endsWith('gl') ? 'webgl2' : 'webgpu');
const current = () => manifest.demo.find(({ id }) => id === $('demo').value);

for (const { id } of manifest.demo) $('demo').add(new Option(ported.includes(id) ? id : `${id} （未移植）`, id));
const [, wanted] = /^#(.+)$/.exec(decodeURIComponent(location.hash)) ?? [];
if (manifest.demo.some(({ id }) => id === wanted)) $('demo').value = wanted;

async function restart() {
    const mine = ++round;
    const demo = current();
    location.hash = demo.id;
    step = 0;
    sides = [];
    const cell = $('cell').value;
    const backend = backendOf(referencesOf(demo, cell)[0]);
    const changes = [demo.patched && 'patched', demo.wrong_on_webgpu && 'corrected'].filter(Boolean).join(' and ');
    const note = changes && backend === 'webgpu' ? `, ${changes}` : '';
    $('pixi-title').textContent = `PixiJS, ${backend === 'webgpu' ? 'WebGPU' : 'WebGL 2'}${note}`;
    showFacts(demo);
    const isPorted = ported.includes(demo.id) && demo[cell] !== 'n/a';
    const opened = await Promise.all([
        openSide('pixi', pageOf({ demo, backend })),
        isPorted
            ? openSide('rpixi', rpixiPageOf({ demo, backend: backendOf(cell) }))
            : closeSide('rpixi', demo[cell] === 'n/a' ? 'n/a' : '未移植'),
    ]);
    if (mine !== round) return;
    sides = opened;
    await advance(1);
}

async function open(frame, url) {
    await new Promise((resolve) => {
        frame.addEventListener('load', resolve, { once: true });
        frame.contentWindow.location.replace(url);
    });
    const { demo } = frame.contentWindow;
    if (!demo) throw new Error('The page did not start.');
    await demo.ready;
    return demo;
}

async function openSide(name, url) {
    const frame = $(name);
    $(`${name}-message`).textContent = '';
    frame.style.visibility = 'visible';
    try {
        return await open(frame, url);
    } catch (error) {
        $(`${name}-message`).textContent = error.message;
        return null;
    }
}

function closeSide(name, message) {
    $(name).contentWindow.location.replace('about:blank');
    $(name).style.visibility = 'hidden';
    $(`${name}-message`).textContent = message;
    return null;
}

/** Resolves with the pictures of both sides when `take` is set. */
async function advance(count, take = false) {
    const mine = round;
    let pictures;
    for (let i = 0; i < count && mine === round; i++) {
        step++;
        const isLast = take && i === count - 1;
        pictures = await Promise.all(sides.map((side) => side?.step(step, isLast)));
    }
    const shots = current().shots.map((shot) => (shot === step ? `[${shot}]` : shot)).join(' ');
    $('status').textContent = `step ${step}, shots ${shots}`;
    return pictures;
}

/** Steps run one after the other, whatever is clicked meanwhile. */
let queue = Promise.resolve();
const enqueue = (task) => {
    queue = queue.then(task).catch((error) => {
        isPlaying = false;
        $('status').textContent = error.message;
    });
    return queue;
};

async function play() {
    isPlaying = !isPlaying;
    $('play').textContent = isPlaying ? 'Pause' : 'Play';
    while (isPlaying) {
        const frame = new Promise((resolve) => requestAnimationFrame(resolve));
        await enqueue(() => advance(1));
        await frame;
    }
    $('play').textContent = 'Play';
}

async function compareNow() {
    const pictures = await advance(1, true);
    if (!pictures[0] || !pictures[1]) {
        $('status').textContent += ': there is nothing to compare';
        return;
    }
    const [reference, candidate, alternative] = await complete(pictures);
    const { failures, differing, allowed } = compare(reference, candidate, alternative);
    $('status').textContent += `: ${differing} pixels differ, ${allowed} may. ${failures.join('; ') || 'Passed.'}`;
}

/** Adds what the comparison needs besides the pictures on the screen: those without texts, and the second reference. */
async function complete([reference, candidate]) {
    const demo = current();
    const cell = $('cell').value;
    const [first, second] = referencesOf(demo, cell).map(backendOf);
    const without = { demo, hasTexts: false };
    const own = await replay(pageOf({ ...without, backend: first, nodes: true }));
    const { pixels } = await replay(rpixiPageOf({ ...without, backend: backendOf(cell) }));
    const shots = [{ ...reference, plain: own.pixels, nodes: own.nodes }, { ...candidate, plain: pixels }];
    if (!second) return shots;
    const other = await replay(pageOf({ demo, backend: second }));
    const { pixels: plain } = await replay(pageOf({ ...without, backend: second }));
    return [...shots, { ...other, plain }];
}

/** Runs a page from the beginning to the current step, out of sight, and returns its picture. */
async function replay(url) {
    const frame = document.createElement('iframe');
    Object.assign(frame.style, { position: 'fixed', left: '200vw' });
    document.body.append(frame);
    try {
        const demo = await open(frame, url);
        for (let number = 1; number < step; number++) await demo.step(number);
        return await demo.step(step, true);
    } finally {
        frame.remove();
    }
}

function showFacts(demo) {
    const rows = ['source', 'kind', 'features', 'p_gpu', 'p_gl', 'r_gpu', 'r_gl', 'r_n', 'unsupported', 'adapted'];
    rows.push('wrong_on_webgpu', 'not_applicable', 'gsap', 'decision', 'waiting', 'note');
    $('facts').replaceChildren(
        ...rows.filter((name) => demo[name]).flatMap((name) => {
            const [title, value] = [document.createElement('dt'), document.createElement('dd')];
            title.textContent = name;
            value.textContent = [demo[name]].flat().join('; ');
            return [title, value];
        }),
    );
}

function fit() {
    for (const name of ['pixi', 'rpixi']) {
        const frame = $(name);
        frame.style.transform = `scale(${frame.parentElement.clientWidth / 1280})`;
    }
}

addEventListener('resize', fit);
fit();
$('demo').addEventListener('change', () => enqueue(restart));
$('cell').addEventListener('change', () => enqueue(restart));
$('restart').addEventListener('click', () => enqueue(restart));
$('play').addEventListener('click', play);
$('step').addEventListener('click', () => enqueue(() => advance(1)));
$('compare').addEventListener('click', () => enqueue(compareNow));
$('next').addEventListener('click', () =>
    enqueue(() => {
        const next = current().shots.find((shot) => shot > step);
        return next && advance(next - step);
    }),
);
/** For the tests of the harness. */
globalThis.viewer = { idle: () => queue, step: () => step };
enqueue(restart);
