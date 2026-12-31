// Decides whether a picture of rpixi shows the same as that of PixiJS. The rules are in README.md. The page that
// shows both sides next to each other uses this file as well.

const TOLERANCE = 4;
/** Of the pixels that differ from the background. */
const MAX_SHARE = 0.006;
const MIN_PIXELS = 20;
const BLOCK = 32;
const MAX_BLOCK_SHARE = 0.25;
const TEXT = { position: 2, size: 0.05, coverage: 0.25, margin: 2 };

/**
 * @typedef {object} Shot
 * @property {number} width
 * @property {number} height
 * @property {Uint8ClampedArray} pixels - RGBA, not premultiplied
 * @property {number[]} [background] - RGBA from 0 to 255. Only the shot of PixiJS needs it
 * @property {object[]} texts - as `describeTexts` in page/pixi.js returns them
 */

/**
 * @param {Shot} reference - drawn by PixiJS
 * @param {Shot} candidate - drawn by rpixi
 * @returns {{ failures: string[], differing: number, allowed: number }}
 */
export function compare(reference, candidate) {
    const { width, height, background } = reference;
    if (candidate.width !== width || candidate.height !== height) {
        const size = `${candidate.width}×${candidate.height}`;
        return { failures: [`size is ${size} instead of ${width}×${height}`], differing: 0, allowed: 0 };
    }
    const failures = [];
    const left = premultiply(reference.pixels);
    const right = premultiply(candidate.pixels);
    const empty = premultiply(new Uint8ClampedArray(background));

    const isText = new Uint8Array(width * height);
    compareTexts({ reference, candidate, left, right, empty, isText, failures });

    let content = 0;
    let differing = 0;
    const columns = Math.ceil(width / BLOCK);
    const blocks = new Uint32Array(columns * Math.ceil(height / BLOCK));
    for (let i = 0; i < width * height; i++) {
        if (isText[i]) continue;
        if (differs(left, i, empty, 0)) content++;
        if (!differs(left, i, right, i)) continue;
        differing++;
        blocks[Math.floor(Math.floor(i / width) / BLOCK) * columns + Math.floor((i % width) / BLOCK)]++;
    }
    const allowed = Math.max(MIN_PIXELS, Math.floor(content * MAX_SHARE));
    if (differing > allowed) failures.push(`${differing} pixels differ, ${allowed} may`);
    const worst = blocks.reduce((best, count, i) => (count > blocks[best] ? i : best), 0);
    if (blocks[worst] > BLOCK * BLOCK * MAX_BLOCK_SHARE) {
        const [x, y] = [(worst % columns) * BLOCK, Math.floor(worst / columns) * BLOCK];
        failures.push(`${blocks[worst]} pixels differ in the block at ${x},${y}`);
    }
    return { failures, differing, allowed };
}

function compareTexts({ reference, candidate, left, right, empty, isText, failures }) {
    const { width, height } = reference;
    const count = Math.max(reference.texts.length, candidate.texts.length);
    for (let i = 0; i < count; i++) {
        const [expected, found] = [reference.texts[i], candidate.texts[i]];
        if (!expected || !found) {
            const { text } = expected ?? found;
            failures.push(`text ${i} (${JSON.stringify(text)}) is ${expected ? 'missing' : 'not in PixiJS'}`);
            continue;
        }
        const name = `text ${i} (${JSON.stringify(expected.text.slice(0, 30))})`;
        for (const key of ['text', 'size', 'lines', 'color']) {
            if (expected[key] !== found[key]) failures.push(`${name}: ${key} is ${found[key]}, not ${expected[key]}`);
        }
        const [a, b] = [expected.bounds, found.bounds];
        for (const axis of [0, 1]) {
            if (Math.abs(a[axis] - b[axis]) > TEXT.position) {
                failures.push(`${name}: ${'xy'[axis]} is ${b[axis]}, not ${a[axis]}`);
            }
            if (Math.abs(a[axis + 2] - b[axis + 2]) > a[axis + 2] * TEXT.size) {
                failures.push(`${name}: ${['width', 'height'][axis]} is ${b[axis + 2]}, not ${a[axis + 2]}`);
            }
        }
        const covered = [
            [left, a],
            [right, b],
        ].map(([pixels, bounds]) => {
            let covered = 0;
            for (const i of pixelsOf(bounds, 0, width, height)) if (differs(pixels, i, empty, 0)) covered++;
            return covered;
        });
        if (Math.abs(covered[0] - covered[1]) > covered[0] * TEXT.coverage) {
            failures.push(`${name}: covers ${covered[1]} pixels, not ${covered[0]}`);
        }
        for (const bounds of [a, b]) {
            for (const i of pixelsOf(bounds, TEXT.margin, width, height)) isText[i] = 1;
        }
    }
}

function* pixelsOf([x, y, w, h], margin, width, height) {
    const right = Math.min(Math.ceil(x + w) + margin, width);
    const bottom = Math.min(Math.ceil(y + h) + margin, height);
    for (let row = Math.max(Math.floor(y) - margin, 0); row < bottom; row++) {
        for (let column = Math.max(Math.floor(x) - margin, 0); column < right; column++) yield row * width + column;
    }
}

function premultiply(pixels) {
    const result = new Uint8ClampedArray(pixels.length);
    for (let i = 0; i < pixels.length; i += 4) {
        const alpha = pixels[i + 3];
        for (let c = 0; c < 3; c++) result[i + c] = (pixels[i + c] * alpha) / 255;
        result[i + 3] = alpha;
    }
    return result;
}

function differs(a, i, b, j) {
    for (let c = 0; c < 4; c++) if (Math.abs(a[i * 4 + c] - b[j * 4 + c]) > TOLERANCE) return true;
    return false;
}

/** The cell of PixiJS that a cell of rpixi is compared with. */
export function referenceOf(demo, cell) {
    const isRight = demo.p_gpu === 'run' && !demo.narrow_shadow;
    return cell !== 'r_gl' && isRight ? 'p_gpu' : 'p_gl';
}

/** A picture with nothing but the background. It must never pass. */
export function blank({ width, height, background }) {
    const pixels = new Uint8ClampedArray(width * height * 4);
    for (let i = 0; i < pixels.length; i++) pixels[i] = background[i % 4];
    return { width, height, pixels, texts: [] };
}
