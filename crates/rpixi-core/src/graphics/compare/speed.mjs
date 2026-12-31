// Measures PixiJS with the same work as speed.rs.
//
// node speed.mjs <pixi.mjs> <tiger.svg>

import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const [library, file] = process.argv.slice(2);
const PIXI = await import(pathToFileURL(library));

/** The few parts of the DOM that PixiJS needs to read SVG. */
class Element {
    children = [];
    constructor(name, attributes) {
        this.nodeName = name;
        this.attributes = attributes;
    }
    get id() {
        return this.getAttribute('id') ?? '';
    }
    getAttribute(name) {
        return this.attributes.get(name) ?? null;
    }
    querySelectorAll() {
        return [];
    }
}

function parse(text) {
    const open = [new Element('document', new Map())];
    for (const [, end, name, attributes, isEmpty] of text.matchAll(/<(\/?)([a-z]+)((?:\s+[\w:-]+="[^"]*")*)\s*(\/?)>/gi)) {
        if (end) {
            open.pop();
            continue;
        }
        const pairs = [...attributes.matchAll(/([\w:-]+)="([^"]*)"/g)].map(([, key, value]) => [key, value]);
        const element = new Element(name, new Map(pairs));
        open.at(-1).children.push(element);
        if (!isEmpty) open.push(element);
    }
    return open[0].children[0];
}

/** Prints milliseconds after a warm-up. */
function measure(name, work, times = 200) {
    for (let i = 0; i < times; i++) work(i);
    const durations = Array.from({ length: times }, (_, i) => {
        const start = performance.now();
        work(i);
        return performance.now() - start;
    });
    durations.sort((a, b) => a - b);
    console.log(`${name}: ${durations[0].toFixed(3)} ms at best, ${durations[times >> 1].toFixed(3)} ms median`);
}

function shapes(context, frame) {
    for (let i = 0; i < 1000; i++) {
        const x = (i % 40) * 20;
        const y = Math.floor(i / 40) * 20;
        const size = 5 + ((i + frame) % 5);
        if (i % 4 === 0) context.rect(x, y, size, size);
        else if (i % 4 === 1) context.circle(x, y, size);
        else if (i % 4 === 2) context.roundRect(x, y, size * 2, size, 3);
        else context.star(x, y, 5, size, size / 2, 0);
        context.fill({ color: (i * 2654435) & 0xffffff });
        if (i % 2 === 0) context.stroke({ color: 0, width: 2 });
    }
}

function spiral(count, frame = 0) {
    const points = [];
    for (let i = 0; i < count; i++) {
        const angle = i * 0.05;
        const radius = 1 + (i * 0.05) + (frame % 3) + (i % 2);
        points.push(Math.cos(angle) * radius, Math.sin(angle) * radius);
    }
    return points;
}

function wreath(count) {
    const points = [];
    for (let i = 0; i < count; i++) {
        const angle = i / count * Math.PI * 2;
        const radius = 300 + (Math.sin(angle * 40) * 100) + ((i % 2) * 5);
        points.push(Math.cos(angle) * radius, Math.sin(angle) * radius);
    }
    return points;
}

const gpu = new PIXI.GpuGraphicsContext();
const build = (context) => {
    gpu.reset();
    PIXI.buildContextBatches(context, gpu);
};

console.log(`Node ${process.version}, PixiJS ${PIXI.VERSION}`);
const root = parse(readFileSync(file, 'utf8'));
const tiger = () => PIXI.SVGParser(root, new PIXI.GraphicsContext());
measure('tiger.svg, elements to instructions', tiger, 100);
const context = tiger();
measure('tiger.svg, triangles', () => {
    // PixiJS keeps the shapes of a path but not their outlines.
    build(context);
}, 100);
measure('tiger.svg, bounds and 1000 hit tests', () => {
    context.dirty = true;
    context._boundsDirty = true;
    context.bounds;
    for (let i = 0; i < 1000; i++) context.containsPoint({ x: ((i * 37) % 600) - 200, y: ((i * 59) % 600) - 200 });
}, 20);

const first = new PIXI.GraphicsContext();
measure('1000 shapes, new context', (frame) => {
    const context = new PIXI.GraphicsContext();
    shapes(context, frame);
    build(context);
});
measure('1000 shapes, cleared and drawn again', (frame) => {
    first.clear();
    shapes(first, frame);
    build(first);
});
const line = new PIXI.GraphicsContext();
measure('a line with 10000 points, round joins', (frame) => {
    line.clear().poly(spiral(10000, frame), false).stroke({ width: 3, join: 'round' });
    build(line);
});
measure('a line with 1000 points, miter joins', (frame) => {
    line.clear().poly(spiral(1000, frame), false).stroke({ width: 3 });
    build(line);
});
const polygon = wreath(4000);
measure('a polygon with 4000 points', () => {
    line.clear().poly(polygon, true).fill(0xffffff);
    build(line);
});
