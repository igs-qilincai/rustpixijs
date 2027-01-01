// Compares SVG files as textures on the desktop, where resvg draws them, with those of the pinned Chrome:
//
//     node crates/rpixi/tests/compare-svg.mjs [SVG file[:width:height[:resolution]]]...
//
// Without arguments it draws pictures of PixiJS, some of them in several sizes. Fails if a picture has another size, or
// if this does not hold for the means of its blocks of 8 x 8 pixels, premultiplied by alpha:
//
// - Blocks without edges differ by up to 4 of 255. An edge is where a pixel of Chrome differs by more than 16 from
//   one next to it.
// - Blocks with edges are at most 7, and 1 on average, away from what lies between Chrome with and without the GPU,
//   which smooth edges in different ways.
//
// To show that this finds mistakes, the pictures are also drawn up to one pixel beside their place, which has to
// fail. Files with text only need the right size, and text in the right place, because Chrome on macOS draws it
// bolder. Writes to target/ only.

import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { basename, join, resolve } from 'node:path';

import { Chrome } from '../../../tests/visual/driver/chrome.mjs';
import { serve } from '../../../tests/visual/driver/server.mjs';
import { ROOT, runOrThrow, UPSTREAM } from '../../../tests/visual/driver/tools.mjs';

const OUTPUT = join(ROOT, 'target/compare-svg');
const BLOCK = 8;
const LIMITS = { edge: 16, flat: 4, block: 7, mean: 1, textPlace: 2 };
const SHIFTS = [0.5, 1].flatMap((by) => [[by, 0], [0, -by], [by * Math.SQRT1_2, by * Math.SQRT1_2]]);

// From the scene svg-decimal-resolution
const CIRCLE = `<svg xmlns="http://www.w3.org/2000/svg" width="80" height="80">
    <circle cx="40" cy="40" r="39" fill="#ffffff" stroke="#ff0000" stroke-width="2"/></svg>`;

function pictures(files) {
    if (files.length > 0) {
        return files.map((file) => {
            const [, path, width, height, resolution] = file.match(/^(.*?)(?::(\d+):(\d+)(?::([\d.]+))?)?$/);
            const size = width ? { width: Number(width), height: Number(height) } : {};
            const source = readFileSync(resolve(path), 'utf8');
            return { name: basename(path), source, resolution: Number(resolution ?? 1), ...size };
        });
    }
    const upstream = (path, size = {}) => {
        const source = readFileSync(join(UPSTREAM, path), 'utf8');
        return { name: basename(path), source, resolution: 1, ...size };
    };
    return [
        upstream('examples/assets/tiger.svg'),
        // The demo sprite_svg_custom-data
        upstream('examples/assets/tiger.svg', { width: 150, height: 150, resolution: 4 }),
        upstream('examples/assets/tiger.svg', { width: 900, height: 900 }),
        upstream('tests/visual/assets/logo.svg'),
        upstream('tests/utils/assets/spritesheet/svgSpritesheet.svg'),
        upstream('scripts/resources/favicon.svg'),
        { name: 'circle', source: CIRCLE, resolution: 1 },
        { name: 'circle', source: CIRCLE, resolution: 1.0125 },
    ];
}

/** Runs in Chrome. Draws like PixiJS and reads the pixels as WebGL gets them. */
async function drawInChrome({ index, width, height, resolution }) {
    const image = new Image();
    image.src = `/sources/${index}.svg`;
    await image.decode();
    width ??= image.width;
    height ??= image.height;
    const size = [Math.ceil(width * resolution), Math.ceil(height * resolution)];
    for (const [name, options] of [['gpu', {}], ['cpu', { willReadFrequently: true }]]) {
        const canvas = document.createElement('canvas');
        [canvas.width, canvas.height] = size;
        const context = canvas.getContext('2d', options);
        context.imageSmoothingEnabled = true;
        context.imageSmoothingQuality = 'high';
        context.drawImage(image, 0, 0, width * resolution, height * resolution);
        const gl = document.createElement('canvas').getContext('webgl2');
        gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
        gl.pixelStorei(gl.UNPACK_PREMULTIPLY_ALPHA_WEBGL, true);
        gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, gl.RGBA, gl.UNSIGNED_BYTE, canvas);
        gl.bindFramebuffer(gl.FRAMEBUFFER, gl.createFramebuffer());
        gl.framebufferTexture2D(
            gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, gl.getParameter(gl.TEXTURE_BINDING_2D), 0,
        );
        const pixels = new Uint8Array(size[0] * size[1] * 4);
        gl.readPixels(0, 0, ...size, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
        await fetch(`/pixels/${index}.${name}`, { method: 'POST', body: pixels });
        gl.getExtension('WEBGL_lose_context').loseContext();
    }
    return size;
}

async function drawAllInChrome(all) {
    all.forEach(({ source }, index) => writeFileSync(join(OUTPUT, `${index}.svg`), source));
    writeFileSync(join(OUTPUT, 'index.html'), '<!doctype html>');
    const save = (path, body) => writeFileSync(join(OUTPUT, basename(path)), body);
    const server = await serve({ '/sources/': OUTPUT }, '/hidden/', save);
    const chrome = await Chrome.launch();
    try {
        const page = await chrome.newPage();
        await page.open(`${server.url}/sources/index.html`);
        await page.evaluate("new Promise((done) => document.readyState === 'complete' ? done() : onload = done)");
        const drawn = [];
        for (const [index, { width, height, resolution }] of all.entries()) {
            const options = JSON.stringify({ index, width, height, resolution });
            const size = await page.evaluate(`(${drawInChrome})(${options})`, { timeout: 60_000 });
            const read = (name) => ({ size, pixels: readFileSync(join(OUTPUT, `${index}.${name}`)) });
            drawn.push({ gpu: read('gpu'), cpu: read('cpu') });
        }
        return drawn;
    } finally {
        await chrome.close();
        await server.close();
    }
}

async function drawAllOnDesktop(all) {
    const lines = all.map(({ source, width, height, resolution }, index) => {
        writeFileSync(join(OUTPUT, `desktop-${index}.svg`), source);
        return `desktop-${index} ${width ?? '-'} ${height ?? '-'} ${resolution}`;
    });
    writeFileSync(join(OUTPUT, 'list'), lines.join('\n'));
    const test = ['test', '--locked', '-q', '-p', 'rpixi', '--test', 'assets', '--', '--ignored', 'draw_files'];
    await runOrThrow('cargo', test, { env: { RPIXI_SVG_DIR: OUTPUT }, capture: true });
    return all.map((_, index) => {
        const bytes = readFileSync(join(OUTPUT, `desktop-${index}.rgba`));
        const pixels = bytes.subarray(8);
        for (let at = 0; at < pixels.length; at += 4) {
            const alpha = pixels[at + 3];
            for (let channel = 0; channel < 3; channel++) {
                pixels[at + channel] = Math.round((pixels[at + channel] * alpha) / 255);
            }
        }
        return { size: [bytes.readUInt32LE(0), bytes.readUInt32LE(4)], pixels };
    });
}

/** The same picture, some pixels to the right and further down. */
function shifted(picture, [width, height], [x, y]) {
    const { source } = picture;
    const [start] = source.match(/<svg\b[^>]*>/);
    const attribute = (name) => start.match(new RegExp(`\\s${name}=["']([^"']*)`))?.[1];
    const viewBox = attribute('viewBox')?.trim().split(/[\s,]+/).map(Number);
    const unit = (viewBox?.[2] ?? Number.parseFloat(attribute('width'))) / width;
    const unitY = (viewBox?.[3] ?? Number.parseFloat(attribute('height'))) / height;
    const from = source.indexOf(start) + start.length;
    const to = source.lastIndexOf('</svg>');
    const group = `<g transform="translate(${x * unit} ${y * unitY})">${source.slice(from, to)}</g>`;
    return { ...picture, source: source.slice(0, from) + group + source.slice(to) };
}

/** Calls `visit` with the number of the block for each pixel. What is left at the end belongs to the last one. */
function forEachPixel([width, height], visit) {
    const columns = Math.max(1, Math.floor(width / BLOCK));
    const rows = Math.max(1, Math.floor(height / BLOCK));
    for (let y = 0; y < height; y++) {
        const row = Math.min(rows - 1, Math.floor(y / BLOCK));
        for (let x = 0; x < width; x++) {
            visit(row * columns + Math.min(columns - 1, Math.floor(x / BLOCK)), x, y);
        }
    }
    return rows * columns;
}

function means({ size, pixels }) {
    const sums = [];
    forEachPixel(size, (block, x, y) => {
        const sum = (sums[block] ??= [0, 0, 0, 0, 0]);
        const at = (y * size[0] + x) * 4;
        for (let channel = 0; channel < 4; channel++) sum[channel] += pixels[at + channel];
        sum[4]++;
    });
    return sums.map((sum) => sum.slice(0, 4).map((value) => value / sum[4]));
}

/** For each block whether it has an edge. */
function edges({ size, pixels }) {
    const [width, height] = size;
    const result = [];
    forEachPixel(size, (block, x, y) => {
        result[block] ??= false;
        for (let nextY = Math.max(0, y - 1); nextY <= Math.min(height - 1, y + 1); nextY++) {
            for (let nextX = Math.max(0, x - 1); nextX <= Math.min(width - 1, x + 1); nextX++) {
                const [at, next] = [(y * width + x) * 4, (nextY * width + nextX) * 4];
                for (let channel = 0; channel < 4; channel++) {
                    const difference = Math.abs(pixels[at + channel] - pixels[next + channel]);
                    if (difference > LIMITS.edge) result[block] = true;
                }
            }
        }
    });
    return result;
}

function compare(desktop, { gpu, cpu }) {
    const [ours, theirs, others, hasEdge] = [means(desktop), means(gpu), means(cpu), edges(gpu)];
    const result = { flat: 0, block: 0, mean: 0, plain: 0 };
    let count = 0;
    ours.forEach((mean, block) => {
        const plain = Math.max(...mean.map((value, channel) => Math.abs(value - theirs[block][channel])));
        if (!hasEdge[block]) {
            result.flat = Math.max(result.flat, plain);
            return;
        }
        const distance = Math.max(...mean.map((value, channel) => {
            const ends = [theirs[block][channel], others[block][channel]];
            return Math.max(Math.min(...ends) - value, value - Math.max(...ends), 0);
        }));
        result.plain = Math.max(result.plain, plain);
        result.block = Math.max(result.block, distance);
        result.mean += distance;
        count++;
    });
    result.mean /= count || 1;
    result.isGood = ['flat', 'block', 'mean'].every((name) => result[name] <= LIMITS[name]);
    return result;
}

/** The sides of what is drawn. */
function place({ size: [width, height], pixels }) {
    const sides = [width, height, 0, 0];
    for (let at = 3; at < pixels.length; at += 4) {
        if (pixels[at] < 64) continue;
        const [x, y] = [((at - 3) / 4) % width, Math.floor((at - 3) / 4 / width)];
        sides[0] = Math.min(sides[0], x);
        sides[1] = Math.min(sides[1], y);
        sides[2] = Math.max(sides[2], x);
        sides[3] = Math.max(sides[3], y);
    }
    return sides;
}

rmSync(OUTPUT, { recursive: true, force: true });
mkdirSync(OUTPUT, { recursive: true });
const all = pictures(process.argv.slice(2));
const chrome = await drawAllInChrome(all);
const beside = all.flatMap((picture, index) => {
    if (picture.source.includes('<text')) return [];
    return SHIFTS.map((shift) => ({ index, shift, picture: shifted(picture, chrome[index].gpu.size, shift) }));
});
const desktop = await drawAllOnDesktop([...all, ...beside.map(({ picture }) => picture)]);

let failures = 0;
const row = (...cells) => {
    const [name, size, ...others] = cells;
    console.log(name.padEnd(24) + size.padEnd(11) + others.map((cell) => cell.padStart(8)).join(''));
};
console.log('flat: largest difference without edges, up to', LIMITS.flat);
console.log('edge, mean: largest and mean distance with edges, up to', LIMITS.block, 'and', LIMITS.mean);
console.log('gpu: largest difference with edges from Chrome with the GPU, only for information');
console.log('shifted: how many of the shifted pictures were found\n');
row('picture', 'size', 'flat', 'edge', 'mean', 'gpu', 'shifted');
all.forEach((picture, index) => {
    const size = chrome[index].gpu.size;
    const sizeText = size.join('x');
    if (String(desktop[index].size) !== String(size)) {
        failures++;
        row(picture.name, sizeText, `  FAILED: ${desktop[index].size.join('x')} on the desktop`);
        return;
    }
    if (picture.source.includes('<text')) {
        const [ours, theirs] = [place(desktop[index]), place(chrome[index].gpu)];
        const difference = Math.max(...ours.map((side, at) => Math.abs(side - theirs[at])));
        const isGood = difference <= LIMITS.textPlace;
        if (!isGood) failures++;
        row(picture.name, sizeText, `  text, sides differ by ${difference} pixels${isGood ? '' : '  FAILED'}`);
        return;
    }
    const result = compare(desktop[index], chrome[index]);
    const found = beside.map((one, at) => {
        return one.index === index && !compare(desktop[all.length + at], chrome[index]).isGood;
    });
    const count = found.filter(Boolean).length;
    const isGood = result.isGood && count === SHIFTS.length;
    if (!isGood) failures++;
    const numbers = [result.flat, result.block, result.mean, result.plain].map((value) => value.toFixed(2));
    row(picture.name, sizeText, ...numbers, `${count}/${SHIFTS.length}`, isGood ? '' : 'FAILED');
});
if (failures > 0) {
    console.log(`\n${failures} pictures failed.`);
    process.exitCode = 1;
}
