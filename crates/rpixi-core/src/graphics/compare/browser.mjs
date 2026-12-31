// Lets Chrome draw SVG documents, and PixiJS the textures of gradients, for the test in browser.rs.
//
// node browser.mjs <pixi.js> <output directory> [other.svg ...]
//
// `pixi.js` is dist/pixi.js of the npm package. Chrome for Testing is found like in tests/visual.

import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { basename, join } from 'node:path';

import { Chrome } from '../../../../../tests/visual/driver/chrome.mjs';

const [library, output, ...files] = process.argv.slice(2);

const STOPS = '<stop offset="0" stop-color="red"/><stop offset="0.4" stop-color="#fd0"/><stop offset="1" stop-color="blue" stop-opacity="0.3"/>';
const SHAPES = '<rect width="60" height="40" fill="#28c"/><circle cx="60" cy="40" r="30" fill="#e52" stroke="#222" stroke-width="4"/>';
const ZIGZAG = 'M10 80L30 20L50 80L60 50L90 50';
const svg = (attributes, content) => `<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" ${attributes}>${content}</svg>`;
const small = (content) => svg('width="100" height="100"', content);

/** Name, document, and the size to stretch it to if it is not its own. */
const documents = [
    ['size-both', svg('width="80" height="60"', SHAPES)],
    ['size-none', svg('', SHAPES)],
    ['size-view-box', svg('viewBox="0 0 100 80"', SHAPES)],
    ['size-view-box-wide', svg('viewBox="0 0 400 80"', SHAPES)],
    ['size-width', svg('width="120" viewBox="0 0 100 80"', SHAPES)],
    ['size-height', svg('height="120" viewBox="0 0 100 80"', SHAPES)],
    ['size-width-only', svg('width="120"', SHAPES)],
    ['size-height-only', svg('height="90"', SHAPES)],
    ['size-percent', svg('width="50%" height="50%" viewBox="0 0 100 80"', SHAPES)],
    ['size-units', svg('width="1in" height="20mm"', SHAPES)],
    ['ratio-meet', svg('width="160" height="80" viewBox="0 0 100 80"', SHAPES)],
    ['ratio-min', svg('width="160" height="80" viewBox="0 0 100 80" preserveAspectRatio="xMinYMin"', SHAPES)],
    ['ratio-max', svg('width="160" height="80" viewBox="10 10 100 80" preserveAspectRatio="xMaxYMax meet"', SHAPES)],
    ['ratio-slice', svg('width="160" height="80" viewBox="0 0 100 80" preserveAspectRatio="xMidYMin slice"', SHAPES)],
    ['ratio-none', svg('width="160" height="80" viewBox="0 0 100 100" preserveAspectRatio="none"', SHAPES)],
    ['stretched', svg('width="100" height="80" viewBox="0 0 100 80"', SHAPES), 250, 120],
    ['enlarged', svg('width="20" height="16" viewBox="0 0 100 80"', SHAPES), 200, 160],
    ['transforms', small(`<g transform="translate(50 50) rotate(30) scale(0.7)"><g transform="skewX(20), matrix(1 0 0 1 -50 -40)">${SHAPES}</g></g>`)],
    ['transform-invalid', small(`<g transform="translate(20) nonsense(5)">${SHAPES}</g>`)],
    ['inheritance', small('<g fill="red" stroke="#080" stroke-width="3" style="fill:#fa0"><rect x="10" y="10" width="30" height="30"/><rect x="50" y="10" width="30" height="30" fill="none"/><g stroke="none" color="blue"><rect x="10" y="50" width="30" height="30" fill="currentColor"/><rect x="50" y="50" width="30" height="30" fill-opacity="0.5"/></g></g>')],
    ['opacity', small('<g opacity="0.5"><rect width="50" height="50" fill="red"/><rect x="50" y="50" width="50" height="50" fill="rgba(0,0,255,0.5)"/></g><rect x="50" width="50" height="50" opacity="50%"/>')],
    ['hidden', small('<g visibility="hidden"><rect width="50" height="50"/><rect x="50" width="50" height="50" visibility="visible"/></g><rect y="50" width="50" height="50" display="none"/>')],
    ['evenodd', small('<path fill-rule="evenodd" d="M0 0H100V100H0ZM20 20H80V80H20ZM40 40H60V60H40Z"/>')],
    ['nonzero-same', small('<path d="M0 0H100V100H0ZM20 20H80V80H20Z"/>')],
    ['nonzero-opposite', small('<path d="M0 0H100V100H0ZM20 20V80H80V20ZM40 40H60V60H40Z"/>')],
    ['separate-holes', small('<path fill-rule="evenodd" d="M0 0H45V100H0ZM10 10H30V30H10ZM10 60H30V90H10ZM55 0H100V100H55ZM65 40H90V60H65Z"/>')],
    ['touching', small('<path d="M10 10H50V90H10ZM50 10H90V90H50Z"/>')],
    ['overlapping', small('<path d="M10 10H60V60H10ZM40 40H90V90H40Z"/>')],
    ['star-nonzero', small('<path d="M50 5L79 95L3 39H97L21 95Z"/>')],
    ['star-evenodd', small('<path fill-rule="evenodd" d="M50 5L79 95L3 39H97L21 95Z"/>')],
    ['open-fill', small('<path d="M10 10L90 20L50 90" stroke="red" stroke-width="5"/>')],
    ['curves', small('<path fill="none" stroke="black" stroke-width="3" d="M10 50C10 10 50 10 50 50S90 90 90 50M10 80q20 -30 40 0t40 0"/>')],
    ['arcs', small('<path fill="#8cf" stroke="black" d="M30 50a20 30 30 1 1 40 0ZM10 90A5 5 0 0 1 90 90m-70 0a30 10 0 00 50 0"/>')],
    ['compact-data', small('<path stroke="black" fill="none" d="M10.5.5l20-.5.5 90M50 50a10 10 0 1130 0 1e1 5 0 00-9-5zl5 5"/>')],
    ['data-error', small('<path stroke="black" fill="none" stroke-width="4" d="M10 10L90 50L10 90L50 x L90 90"/>')],
    ...['butt', 'round', 'square'].map((cap) => [`cap-${cap}`, small(`<path fill="none" stroke="black" stroke-width="12" stroke-linecap="${cap}" d="M20 20L80 30M50 60h0M20 80L80 80"/>`)]),
    ...['miter', 'round', 'bevel'].map((join) => [`join-${join}`, small(`<path fill="none" stroke="black" stroke-width="12" stroke-linejoin="${join}" d="${ZIGZAG}"/>`)]),
    ['miter-limit', small(`<path fill="none" stroke="black" stroke-width="8" stroke-miterlimit="2" d="${ZIGZAG}"/>`)],
    ['closed-stroke', small('<path fill="none" stroke="black" stroke-width="10" d="M20 20H80V80H20Z"/>')],
    ['dashes', small('<circle cx="50" cy="50" r="40" fill="none" stroke="red" stroke-width="6" stroke-dasharray="12 5 3"/><path d="M20 50H80" stroke="blue" stroke-width="6" stroke-dasharray="10,5" stroke-dashoffset="4"/>')],
    ['uneven-stroke', small('<g transform="scale(1 0.3)"><circle cx="50" cy="160" r="35" fill="none" stroke="black" stroke-width="12"/></g>')],
    ['thin-strokes', small('<path fill="none" stroke="black" stroke-width="0.3" d="M10 10L90 30M10 50C30 20 60 90 90 50"/>')],
    ['shapes', small('<rect x="5" y="5" width="40" height="30" rx="10"/><rect x="55" y="5" width="40" height="30" rx="5" ry="15" fill="red"/><ellipse cx="25" cy="60" rx="20" ry="10" fill="green"/><line x1="55" y1="50" x2="95" y2="70" stroke="blue" stroke-width="3"/><polyline points="5,80 20,95 35,80" fill="#fa0" stroke="black"/><polygon points="55 80 70 95 85 80" fill="none" stroke="black"/>')],
    ['percentages', svg('width="200" height="100" viewBox="0 0 100 50"', '<rect x="10%" y="10%" width="50%" height="50%" fill="red"/><circle cx="75%" cy="50%" r="10%" stroke="black" stroke-width="2%"/>')],
    ['linear-local', small(`<linearGradient id="a">${STOPS}</linearGradient><rect x="10" y="10" width="80" height="50" fill="url(#a)"/>`)],
    ['linear-diagonal', small(`<linearGradient id="a" x1="0" y1="0" x2="1" y2="1">${STOPS}</linearGradient><rect x="10" y="10" width="80" height="40" fill="url(#a)"/>`)],
    ['linear-reversed', small(`<linearGradient id="a" x1="100%" y1="0" x2="0" y2="100%">${STOPS}</linearGradient><rect x="10" y="10" width="80" height="40" fill="url(#a)"/>`)],
    ['linear-global', small(`<linearGradient id="a" gradientUnits="userSpaceOnUse" x1="20" y1="20" x2="70" y2="60">${STOPS}</linearGradient><g transform="rotate(20 50 50)"><rect x="10" y="10" width="80" height="70" fill="url(#a)"/></g>`)],
    ['linear-transform', small(`<linearGradient id="a" gradientTransform="rotate(45) scale(0.5)">${STOPS}</linearGradient><rect x="10" y="10" width="80" height="50" fill="url(#a)"/>`)],
    ['linear-spread', small(`<linearGradient id="a" x2="0.25" spreadMethod="repeat">${STOPS}</linearGradient><linearGradient id="b" x2="0.25" spreadMethod="reflect">${STOPS}</linearGradient><rect x="10" y="10" width="80" height="30" fill="url(#a)"/><rect x="10" y="60" width="80" height="30" fill="url(#b)"/>`)],
    ['radial-local', small(`<radialGradient id="a">${STOPS}</radialGradient><rect x="10" y="20" width="80" height="50" fill="url(#a)"/>`)],
    ['radial-focus', small(`<radialGradient id="a" cx="0.6" cy="0.5" r="0.4" fx="0.4" fy="0.4">${STOPS}</radialGradient><rect x="10" y="10" width="80" height="80" fill="url(#a)"/>`)],
    ['radial-global', small(`<radialGradient id="a" gradientUnits="userSpaceOnUse" cx="40" cy="50" r="30">${STOPS}</radialGradient><circle cx="50" cy="50" r="45" fill="url(#a)"/>`)],
    ['gradient-link', small(`<linearGradient id="b" xlink:href="#a" y2="1"/><linearGradient id="a" x2="0">${STOPS}</linearGradient><rect x="10" y="10" width="80" height="50" fill="url(#b)"/>`)],
    ['gradient-stroke', small(`<linearGradient id="a">${STOPS}</linearGradient><circle cx="50" cy="50" r="35" fill="none" stroke="url(#a)" stroke-width="12"/>`)],
    ['gradient-missing', small('<rect width="50" height="50" fill="url(#none) red"/><rect x="50" y="50" width="50" height="50" fill="url(#none)"/>')],
    ['use', small('<defs><g id="a"><rect width="20" height="20"/><circle cx="30" cy="10" r="8" fill="red"/></g><symbol id="s" viewBox="0 0 10 10"><rect width="10" height="10" fill="#0a0"/></symbol></defs><use href="#a" x="10" y="10" fill="blue"/><use xlink:href="#a" transform="rotate(45 50 50)"/><use href="#s" x="60" y="60" width="30" height="30"/>')],
    ['nested', small(`<svg x="20" y="20" width="60" height="60" viewBox="0 0 100 80">${SHAPES}</svg>`)],
    ['translucent', small('<g fill-opacity="0.5" stroke-opacity="0.5"><path d="M10 10H60V60H10ZM40 40H90V90H40Z"/><path d="M5 95L95 5L95 60L20 5" fill="none" stroke="red" stroke-width="14" stroke-linejoin="round" stroke-linecap="round"/></g>')],
    ['overlapping-evenodd', small('<path fill-rule="evenodd" d="M10 10H60V60H10ZM40 40H90V90H40Z"/><path fill-rule="evenodd" fill="red" d="M10 70a15 15 0 1 1 30 0a15 15 0 1 1 -30 0M25 70a15 15 0 1 1 30 0a15 15 0 1 1 -30 0"/>')],
    ['overlapping-opposite', small('<path d="M10 10H70V70H10ZM30 30V90H90V30Z"/>')],
    ['loops', small('<path d="M10 50C120 -40 120 140 10 50M90 10C-60 60 90 120 60 20Z" fill="#06c" stroke="black" stroke-opacity="0.4" stroke-width="6"/>')],
    ['radial-spread', small(`<radialGradient id="a" r="0.2" spreadMethod="repeat">${STOPS}</radialGradient><radialGradient id="b" r="0.2" fx="0.4" spreadMethod="reflect">${STOPS}</radialGradient><rect x="10" y="5" width="80" height="40" fill="url(#a)"/><rect x="10" y="55" width="80" height="40" fill="url(#b)"/>`)],
    ['radial-ring', small(`<radialGradient id="a" fr="0.2">${STOPS}</radialGradient><rect x="10" y="10" width="80" height="80" fill="none" stroke-width="20" stroke="url(#a)"/>`)],
    ['use-in-circles', small('<g id="a"><rect width="30" height="30"/><use href="#b" x="10" y="10"/></g><g id="b" fill="red"><circle cx="70" cy="70" r="10"/><use href="#a" x="10" y="10"/></g>')],
    ['use-itself', small('<g id="a"><rect width="30" height="30"/><use href="#a" x="10" y="10"/></g>')],
];
for (const file of files) documents.push([basename(file, '.svg'), readFileSync(file, 'utf8'), 512, 512]);

/** Runs in the page. Returns the natural size and the pixels, both as in PixiJS. */
async function drawDocument(text, width, height) {
    const image = new Image();
    image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(text)}`;
    await image.decode();
    const canvas = document.createElement('canvas');
    canvas.width = width ?? image.width;
    canvas.height = height ?? image.height;
    const context = canvas.getContext('2d', { willReadFrequently: true });
    context.drawImage(image, 0, 0, canvas.width, canvas.height);
    const { data } = context.getImageData(0, 0, canvas.width, canvas.height);
    return [image.width, image.height, canvas.width, canvas.height, toBase64(data)];
}

/** Runs in the page. */
function drawGradient(options) {
    const gradient = new PIXI.FillGradient(options);
    gradient.buildGradient();
    const canvas = gradient.texture.source.resource;
    const { width, height } = canvas;
    const { data } = canvas.getContext('2d').getImageData(0, 0, width, height);
    const { a, b, c, d, tx, ty } = gradient.transform;
    return [a, b, c, d, tx, ty, width, height, toBase64(data)];
}

/** Runs in the page. Returns what PixiJS makes of a document in the format of upstream.mjs. */
function describeDocument(text) {
    const context = new PIXI.GraphicsContext();
    const graphics = { batches: [], geometryData: { vertices: [], uvs: [], indices: [] } };
    try {
        context.svg(text);
        PIXI.buildContextBatches(context, graphics);
    }
    catch (error) {
        return `failed ${error.message}`;
    }
    const { minX, minY, maxX, maxY } = context.bounds;
    const { vertices, uvs, indices } = graphics.geometryData;
    const lines = [`bounds ${[minX, minY, maxX, maxY].join(' ')}`, `batches ${graphics.batches.length}`];
    for (const batch of graphics.batches) {
        const { attributeOffset: first, attributeSize, indexOffset, indexSize } = batch;
        const corners = (list) => Array.from(list.slice(first * 2, (first + attributeSize) * 2)).join(' ');
        const triangles = indices.slice(indexOffset, indexOffset + indexSize);
        lines.push(
            `batch 0 ${batch.baseColor} ${batch.alpha}`,
            `positions ${corners(vertices)}`,
            `uvs ${corners(uvs)}`,
            `indices ${triangles.map((index) => index - first).join(' ')}`,
        );
    }
    return lines.join('\n');
}

function toBase64(data) {
    let text = '';
    for (let start = 0; start < data.length; start += 8192) {
        text += String.fromCharCode(...data.subarray(start, start + 8192));
    }
    return btoa(text);
}

let state = 1;
function random(min = 0, max = 1) {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return Math.fround(min + ((state >>> 8) / 2 ** 24) * (max - min));
}
const integer = (min, max) => Math.floor(random(min, max + 1));
const point = () => ({ x: random(-0.5, 1.5), y: random(-0.5, 1.5) });

function randomGradient() {
    const isLinear = random() < 0.4;
    const stops = Array.from({ length: integer(1, 5) }, () => ({
        offset: random(),
        color: [0, 0, 0, 0].map((_, channel) => integer(0, 255) / 255 || (channel === 3 ? 1 : 0)),
    }));
    // PixiJS fills the background of radial gradients with the color that is last in the list, wherever its offset is.
    stops.sort((a, b) => a.offset - b.offset);
    const options = {
        colorStops: stops,
        textureSize: [16, 64, 256][integer(0, 2)],
        textureSpace: random() < 0.5 ? 'local' : 'global',
        wrapMode: ['clamp-to-edge', 'repeat', 'mirror-repeat'][integer(0, 2)],
    };
    if (isLinear) return { type: 'linear', start: point(), end: point(), ...options };
    const center = point();
    return {
        type: 'radial',
        center: random() < 0.5 ? center : point(),
        innerRadius: random() < 0.5 ? 0 : random(0, 0.5),
        outerCenter: center,
        outerRadius: random(0.1, 1),
        scale: random() < 0.7 ? 1 : random(0.3, 2),
        rotation: random() < 0.7 ? 0 : random(-3, 3),
        ...options,
    };
}

mkdirSync(output, { recursive: true });
const chrome = await Chrome.launch();
try {
    const page = await chrome.newPage();
    await page.evaluate(`${readFileSync(library, 'utf8')};${drawDocument};${drawGradient};${describeDocument};${toBase64};0`);
    const call = (name, values) => page.evaluate(`${name}(${values.map((v) => JSON.stringify(v) ?? 'undefined')})`);
    const save = (name, pixels) => writeFileSync(join(output, name), Buffer.from(pixels, 'base64'));

    const lines = [];
    for (const [name, text, ...size] of documents) {
        const values = await call('drawDocument', [text, ...size]);
        save(`${name}.rgba`, values.pop());
        writeFileSync(join(output, `${name}.svg`), text);
        writeFileSync(join(output, `${name}.upstream`), await call('describeDocument', [text]));
        lines.push([name, ...values].join(' '));
    }
    writeFileSync(join(output, 'documents.txt'), lines.join('\n'));

    const gradients = [];
    for (let index = 0; index < 60; index++) {
        const options = randomGradient();
        const values = await call('drawGradient', [options]);
        save(`gradient-${index}.rgba`, values.pop());
        const { type, textureSize, textureSpace, wrapMode, colorStops } = options;
        const { start, end, center, innerRadius, outerCenter, outerRadius, scale, rotation } = options;
        const shape = type === 'linear'
            ? [start.x, start.y, end.x, end.y]
            : [center.x, center.y, innerRadius, outerCenter.x, outerCenter.y, outerRadius, scale, rotation];
        const stops = colorStops.flatMap(({ offset, color }) => [offset, ...color]);
        gradients.push([type, textureSpace, wrapMode, textureSize, ...values, ...shape, ...stops].join(' '));
    }
    writeFileSync(join(output, 'gradients.txt'), gradients.join('\n'));
    console.log(`${chrome.version}: ${documents.length} documents and ${gradients.length} gradients`);
} finally {
    await chrome.close();
}
