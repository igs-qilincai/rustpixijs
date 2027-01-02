// Offers a demo of rpixi in the way that tests/demos/page/runner.js offers the original. Its header explains the parts.

import { readCanvas, registerWorker } from '/harness/shared.js';
import { Pointer } from '/harness/input.js';
import init, { DemoPlayer } from './demos.js';

const query = new URLSearchParams(location.search);
const canvas = document.getElementById('demo-canvas');
const pointer = new Pointer(1);
const manual = [];
let scripting = false;
let drawing;
let player;
let lastStep = 0;

async function start() {
    await registerWorker();
    const [list] = await Promise.all([fetch('/demos.json').then((response) => response.text()), init()]);
    const options = {
        demo: query.get('demo'),
        backend: query.get('backend'),
        copies: Number(query.get('copies') ?? 1),
        input: JSON.parse(query.get('input') ?? '[]'),
        hasTexts: query.get('texts') !== '0',
        size: [innerWidth, innerHeight],
        reference: new URL('/reference/', location.href).href,
    };
    player = await DemoPlayer.open(canvas, list, JSON.stringify(options));
    drawing = player.offscreen ?? canvas;
    // Keep the controls live even in the viewer with the input script turned off.
    const entry = JSON.parse(list).demo.find(({ id }) => id === options.demo);
    const controls = new Map(entry.input.filter(({ target }) => target).map(({ target, kind }) => [target, kind]));
    for (const [target, kind] of controls) {
        const click = kind === 'click';
        // The origin demo starts its rotation over when the user releases
        // a slider. The HTML form updates while dragging.
        const slider = entry.id === 'container_transform_origin' && (target === '#originX' || target === '#originY');
        const name = click ? 'click' : slider ? 'change' : 'input';
        document.addEventListener(name, (event) => {
            if (scripting) return;
            const element = document.querySelector(target);
            if (element?.contains(event.target)) manual.push([target, click ? '' : element.value]);
        });
    }
}

// The player calls this between two events of the script. It runs the Rust
// callback itself, so the DOM events must not enter the manual queue as well.
function dispatchControl(target, value, click) {
    scripting = true;
    try {
        pointer.apply({ kind: click ? 'click' : 'set', target, value });
    } finally {
        scripting = false;
    }
}

async function step(number, take = false) {
    await demo.prepare(number);
    demo.frame();
    // The browser clears the drawing buffer once this task is over.
    const result = take ? takePicture() : undefined;
    await demo.settled();
    return result;
}

function takePicture() {
    if (!player.hasDrawn()) throw new Error(`nothing is drawn in step ${lastStep}, so it cannot be a shot`);
    const { left, top, width } = canvas.getBoundingClientRect();
    return {
        width: drawing.width,
        height: drawing.height,
        place: [left, top, width / drawing.width],
        pixels: readCanvas(drawing),
        ...JSON.parse(player.describe()),
        order: demo.order,
    };
}

const demo = {
    ready: start(),
    get canvas() {
        return drawing;
    },
    dispatchControl,
    suspendGc: () => player.suspendGc(),
    step,
    prepare: (number) => {
        lastStep = number;
        return player.prepare(number, manual.length ? JSON.stringify(manual.splice(0)) : undefined);
    },
    frame: () => player.frame(),
    settled: () => player.settled(),
    get order() {
        return player.hasDrawn() ? ['draw'] : [];
    },
    // Only wanted from PixiJS, which has drawn the SVG files that the desktop gets.
    svgs: () => [],
    report: () => ({ faces: [], glyphs: {}, size: [drawing.width, drawing.height] }),
};
globalThis.demo = demo;
demo.ready.catch(() => {});
