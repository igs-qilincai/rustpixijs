// Offers a demo of rpixi in the way that tests/demos/page/runner.js offers the original. Its header explains the parts.

import { readCanvas, registerWorker } from '/harness/shared.js';
import init, { DemoPlayer } from './demos.js';

const query = new URLSearchParams(location.search);
const canvas = document.createElement('canvas');
let player;
let lastStep = 0;

async function start() {
    await registerWorker();
    const [list] = await Promise.all([fetch('/demos.json').then((response) => response.text()), init()]);
    document.body.append(canvas);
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
        width: canvas.width,
        height: canvas.height,
        place: [left, top, width / canvas.width],
        pixels: readCanvas(canvas),
        ...JSON.parse(player.describe()),
        order: demo.order,
    };
}

const demo = {
    ready: start(),
    suspendGc: () => player.suspendGc(),
    step,
    prepare: (number) => {
        lastStep = number;
        return player.prepare(number);
    },
    frame: () => player.frame(),
    settled: () => player.settled(),
    get order() {
        return player.hasDrawn() ? ['draw'] : [];
    },
    // Only wanted from PixiJS, which has drawn the SVG files that the desktop gets.
    svgs: () => [],
    report: () => ({ faces: [], glyphs: {}, size: [canvas.width, canvas.height] }),
};
globalThis.demo = demo;
demo.ready.catch(() => {});
