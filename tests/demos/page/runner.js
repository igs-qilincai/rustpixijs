// Runs the original source of a demo and steps through it. The page is opened with
//
//   run.html?source=<path below reference>&backend=<webgpu|webgl2>&copies=<1, 4, 16 ...>&input=<JSON>&patched=<0|1>
//
// where `patched` selects the corrected files of patches.mjs. `corrected=1` is explained in corrections.js, and `measure=1`
// and `glyphs=chrome` in takeover.js. With `texts=0` the texts are left out of what is drawn, and with `nodes=1` a picture also says which
// pixels show which node. The page offers `globalThis.demo`, which that of rpixi has to offer in the same way:
//
//   ready         resolves when everything the demo loads at first is there. Nothing has moved yet
//   step(n, take) advances to step n = 1, 2, 3 ... in this order: input of the step, timers, animation frame.
//                 With `take` it returns the picture and the texts, otherwise nothing
//   report()      what was used
//
// The performance measurement needs the parts of a step, one after the other:
//
//   prepare(n)    the input of step n, and everything else that has to be waited for
//   frame()       what is timed: runs the timers that are due and the callbacks of the animation frame, and draws all
//                 copies. It returns when the commands are submitted, and never waits. The clock stands at step n already
//   settled()     resolves when what the frame started to load is there

import { differs } from '/driver/compare.mjs';
import { changedRuns } from '/driver/runs.mjs';
import { Pointer } from './input.js';

const STEP = 1000 / 60;
const query = new URLSearchParams(location.search);
const shell = globalThis.demoShell;
const copies = Number(query.get('copies') ?? 1);
shell.options = { backend: query.get('backend'), copies, hasTexts: query.get('texts') !== '0' };

const input = JSON.parse(query.get('input') ?? '[]');
const pointer = new Pointer(1 / Math.sqrt(copies));
let lastStep = 0;
let pixi;

async function start() {
    await registerWorker();
    // `document.fonts` only loads a face when a text asks for it.
    await Promise.all([...document.fonts].map((face) => face.load()));
    pixi = await import('./pixi.js');
    if (query.get('corrected') === '1') await import('./corrections.js');
    for (let copy = 0; copy < copies; copy++) {
        // All copies start with the same numbers. One after the other, so that they do not depend on what loads first.
        shell.resetRandom();
        const files = query.get('patched') === '1' ? 'patched' : 'reference';
        await import(`/${files}/${query.get('source')}${copy ? `?copy=${copy}` : ''}`);
        await shell.settled();
        fail();
    }
    if (!shell.view) throw new Error('the demo did not create a renderer');
}

function fail() {
    if (shell.errors.length > 0) throw new Error(shell.errors.join('\n'));
}

async function registerWorker() {
    if (navigator.serviceWorker.controller) return;
    const controlled = new Promise((resolve) => {
        navigator.serviceWorker.addEventListener('controllerchange', resolve, { once: true });
    });
    await navigator.serviceWorker.register('/sw.js');
    await controlled;
}

async function prepare(number) {
    if (number !== lastStep + 1) throw new Error(`step ${number} does not follow ${lastStep}`);
    lastStep = number;
    shell.time = number * STEP;
    shell.order.length = 0;
    const events = input.filter((event) => event.step <= number && number <= (event.until ?? event.step));
    for (const event of events) {
        pointer.apply(event, number);
        await shell.settled(1);
    }
    await shell.seekVideos();
}

function frame() {
    shell.frame();
    if (shell.isDirty) {
        shell.isDirty = false;
        const { renderer, stage } = shell.view;
        renderer.render({ container: stage });
    }
}

async function step(number, take = false) {
    await prepare(number);
    frame();
    // The browser clears the drawing buffer once this task is over.
    const result = take ? takePicture() : undefined;
    await shell.settled(1);
    return result;
}

const surface = document.createElement('canvas');

function takePixels() {
    const { canvas } = shell.view;
    const { width, height } = canvas;
    if (surface.width !== width) surface.width = width;
    if (surface.height !== height) surface.height = height;
    const context = surface.getContext('2d', { willReadFrequently: true });
    context.clearRect(0, 0, width, height);
    context.drawImage(canvas, 0, 0);
    return context.getImageData(0, 0, width, height).data;
}

function takePicture() {
    // The canvas would be empty or show what the browser kept of an older frame.
    if (!shell.order.includes('draw')) throw new Error(`nothing is drawn in step ${lastStep}, so it cannot be a shot`);
    const { canvas, renderer, stage } = shell.view;
    // One that a page has handed over is not on any page itself.
    const { left, top, width } = canvas.getBoundingClientRect?.() ?? { left: 0, top: 0, width: canvas.width };
    return {
        width: canvas.width,
        height: canvas.height,
        place: [left, top, width / canvas.width],
        pixels: takePixels(),
        background: renderer.background.colorRgba.map((value) => Math.round(value * 255)),
        texts: pixi.describeTexts(stage),
        order: [...shell.order],
        ...(query.get('nodes') === '1' && pixi.measureNodes(takePixels, (a, b) => changedRuns(a, b, differs))),
    };
}

globalThis.demo = {
    ready: start(),
    step,
    prepare,
    frame,
    settled: () => shell.settled(1),
    get order() {
        return shell.order;
    },
    svgs: () => pixi.svgTextures(),
    report: () => ({
        faces: shell.faces,
        glyphs: Object.fromEntries([...shell.glyphs].map(([family, set]) => [family, [...set].join('')])),
        size: [shell.view.canvas.width, shell.view.canvas.height],
    }),
};
globalThis.demo.ready.catch(() => {});
