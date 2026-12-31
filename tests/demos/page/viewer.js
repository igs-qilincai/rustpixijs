// Shows a demo with PixiJS and with rpixi next to each other and steps through both at the same time. The input script
// of the demo runs on both sides.

import { compare, referenceOf } from '/driver/compare.mjs';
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
    const usesWebGl = referenceOf(demo, cell) === 'p_gl';
    const note = demo.patched && !usesWebGl ? ', patched for WebGPU' : '';
    $('pixi-title').textContent = `PixiJS, ${usesWebGl ? 'WebGL 2' : 'WebGPU'}${note}`;
    showFacts(demo);
    const isPorted = ported.includes(demo.id) && demo[cell] !== 'n/a';
    const opened = await Promise.all([
        openSide('pixi', pageOf({ demo, backend: usesWebGl ? 'webgl2' : 'webgpu' })),
        isPorted
            ? openSide('rpixi', rpixiPageOf({ demo, backend: cell === 'r_gl' ? 'webgl2' : 'webgpu' }))
            : closeSide('rpixi', demo[cell] === 'n/a' ? 'n/a' : '未移植'),
    ]);
    if (mine !== round) return;
    sides = opened;
    await advance(1);
}

async function openSide(name, url) {
    const frame = $(name);
    $(`${name}-message`).textContent = '';
    frame.style.visibility = 'visible';
    await new Promise((resolve) => {
        frame.addEventListener('load', resolve, { once: true });
        frame.contentWindow.location.replace(url);
    });
    try {
        const { demo } = frame.contentWindow;
        if (!demo) throw new Error('The page did not start.');
        await demo.ready;
        return demo;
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
    const { failures, differing, allowed } = compare(...pictures);
    $('status').textContent += `: ${differing} pixels differ, ${allowed} may. ${failures.join('; ') || 'Passed.'}`;
}

function showFacts(demo) {
    const rows = ['source', 'kind', 'features', 'p_gpu', 'p_gl', 'r_gpu', 'r_gl', 'r_n', 'unsupported', 'adapted'];
    rows.push('narrow_shadow', 'not_applicable', 'gsap', 'decision', 'waiting', 'note');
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
