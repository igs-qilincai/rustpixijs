// Decides whether a picture of rpixi shows the same as that of PixiJS. The rules are in README.md. The page that
// shows both sides next to each other uses this file as well.

import { pixelsOfRuns } from './runs.mjs';

/** From section 4.2 of PLAN.md. They must not be loosened to let rpixi pass. */
const LIMIT = {
    /** Per channel. */
    tolerance: 4,
    /** Of the pixels that differ from the background. */
    share: 0.006,
    pixels: 20,
    /** Of the pixels that change when PixiJS leaves out a node, */
    nodeShare: 0.5,
    /** of which there have to be so many. Smaller nodes are taken together. */
    nodePixels: 20,
    /** Squares of this size, which overlap by half, */
    block: 32,
    /** may differ in this share of their pixels. */
    blockShare: 0.25,
};
const TEXT = {
    position: 2,
    size: 0.05,
    ink: 0.25,
    /** The pixels with the most ink, */
    strongest: 0.1,
    strongestPixels: 20,
    /**
     * whose average color may differ by this. The texts of the demos differ by up to 25.4 between Chrome and rpixi-text
     * with the same fonts, most of them by less than 1: strokes thinner than a pixel cover less in rpixi.
     */
    color: 28,
    margin: 2,
};

/**
 * @typedef {object} Shot
 * @property {number} width
 * @property {number} height
 * @property {Uint8ClampedArray} pixels - RGBA, not premultiplied
 * @property {Uint8ClampedArray} [plain] - the same without any texts. Pictures of the whole page do not have it
 * @property {object[]} texts - as `describeTexts` in page/pixi.js returns them
 * @property {number[]} [background] - RGBA from 0 to 255. Only for shots of PixiJS
 * @property {{ name: string, runs: ArrayLike<number> }[]} [nodes] - from `measureNodes` in page/pixi.js. The same
 */

/** The cells of PixiJS that a cell of rpixi is compared with. With two, every color between them is right. */
export function referencesOf(demo, cell) {
    if (demo.p_gpu === 'unsupported') return ['p_gl'];
    // On WebGL, wgpu draws upside down compared to PixiJS, so edges are sampled at other places.
    return cell === 'r_gl' ? ['p_gl', 'p_gpu'] : ['p_gpu'];
}

/**
 * @param {Shot} reference - drawn by PixiJS
 * @param {Shot} candidate - drawn by rpixi
 * @param {Shot} [alternative] - drawn by PixiJS with the other backend
 * @returns {{ failures: string[], differing: number, allowed: number }} the numbers are those of the picture, with or
 * without texts, that comes closer to its limit
 */
export function compare(reference, candidate, alternative) {
    const { width, height } = reference;
    const nothing = { differing: 0, allowed: 0 };
    for (const shot of [candidate, alternative]) {
        if (!shot || (shot.width === width && shot.height === height)) continue;
        return { failures: [`size is ${shot.width}×${shot.height} instead of ${width}×${height}`], ...nothing };
    }
    const failures = [];
    if (hasOneColor(candidate.pixels)) failures.push('the picture has only one color');
    if (reference.plain && !candidate.plain) {
        return { failures: [...failures, 'the picture without texts is missing'], ...nothing };
    }
    const isText = new Uint8Array(width * height);
    if (reference.plain) compareTexts({ reference, candidate, isText, failures });

    const results = [compareRegion(reference, [reference.pixels, candidate.pixels, alternative?.pixels], isText)];
    if (reference.plain) {
        // Nothing is left out here. What texts hide or surround shows in this picture.
        const plain = compareRegion(reference, [reference.plain, candidate.plain, alternative?.plain]);
        if (hasOneColor(candidate.plain) && !hasOneColor(reference.plain)) plain.failures.push('it has only one color');
        plain.failures = plain.failures.map((failure) => `without texts: ${failure}`);
        results.push(plain);
    }
    failures.push(...results.flatMap((result) => result.failures));
    const { differing, allowed } = results.sort((a, b) => b.differing / b.allowed - a.differing / a.allowed)[0];
    return { failures, differing, allowed };
}

function compareRegion({ width, height, background, nodes = [] }, [left, right, other], isLeftOut) {
    const failures = [];
    let content = 0;
    let differing = 0;
    const isWrong = new Uint8Array(width * height);
    // Counted in quarters of a block, since blocks overlap by half.
    const cell = LIMIT.block / 2;
    const columns = Math.ceil(width / cell) + 1;
    const rows = Math.ceil(height / cell) + 1;
    const cells = new Uint32Array(columns * rows);
    for (let i = 0; i < width * height; i++) {
        if (isLeftOut?.[i]) continue;
        if (differs(left, i, background, 0)) content++;
        if (!differs(left, i, right, i, other)) continue;
        differing++;
        isWrong[i] = 1;
        cells[Math.floor(Math.floor(i / width) / cell) * columns + Math.floor((i % width) / cell)]++;
    }
    const allowed = allowedOf(content);
    if (differing > allowed) failures.push(`${differing} pixels differ, ${allowed} may`);

    let worst = { count: 0 };
    for (let y = 0; y < rows - 1; y++) {
        for (let x = 0; x < columns - 1; x++) {
            const at = y * columns + x;
            const count = cells[at] + cells[at + 1] + cells[at + columns] + cells[at + columns + 1];
            if (count > worst.count) worst = { count, x: x * cell, y: y * cell };
        }
    }
    if (worst.count > LIMIT.block ** 2 * LIMIT.blockShare) {
        failures.push(`${worst.count} pixels differ in the block at ${worst.x},${worst.y}`);
    }
    if (differing > 0) failures.push(...compareNodes(nodes, isWrong, isLeftOut));
    return { failures, differing, allowed };
}

function allowedOf(content) {
    return Math.max(LIMIT.pixels, Math.floor(content * LIMIT.share));
}

function contentOf(pixels, background) {
    let content = 0;
    for (let i = 0; i < pixels.length / 4; i++) if (differs(pixels, i, background, 0)) content++;
    return content;
}

/** A node that is missing must not get lost in a large picture. */
function compareNodes(nodes, isWrong, isLeftOut) {
    const failures = [];
    const check = (name, pixels) => {
        const wrong = pixels.reduce((count, i) => count + isWrong[i], 0);
        if (wrong > pixels.length * LIMIT.nodeShare) {
            failures.push(`${wrong} of the ${pixels.length} pixels of ${name} differ`);
        }
    };
    const small = new Set();
    for (const { name, runs } of nodes) {
        const pixels = [...pixelsOfRuns(runs)].filter((i) => !isLeftOut?.[i]);
        if (pixels.length >= LIMIT.nodePixels) check(name, pixels);
        else for (const i of pixels) small.add(i);
    }
    check('the smallest nodes', [...small]);
    return failures;
}

/** Rasterizers differ, so texts are compared by what they are, and by how much of which color they add. */
function compareTexts({ reference, candidate, isText, failures }) {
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
        const [ink, foundInk] = [inkOf(reference, a), inkOf(candidate, b)];
        if (Math.abs(ink.amount - foundInk.amount) > ink.amount * TEXT.ink) {
            failures.push(`${name}: has ${Math.round((foundInk.amount / ink.amount) * 100)} % of the ink`);
        }
        if (ink.color.some((value, c) => Math.abs(value - foundInk.color[c]) > TEXT.color)) {
            const [is, isNot] = [foundInk, ink].map(({ color }) => color.map(Math.round).join(' '));
            failures.push(`${name}: its color is ${is}, not ${isNot}`);
        }
        for (const bounds of [a, b]) for (const j of pixelsOf(bounds, reference)) isText[j] = 1;
    }
}

/**
 * What a text adds to the pixels within its bounds: the sum of the largest change of each, and the average color of those
 * that change most, which are the ones inside of strokes.
 */
export function inkOf({ pixels, plain, width, height }, bounds) {
    const inked = [];
    for (const i of pixelsOf(bounds, { width, height })) {
        let amount = 0;
        for (let c = 0; c < 4; c++) amount = Math.max(amount, Math.abs(channel(pixels, i, c) - channel(plain, i, c)));
        if (amount > 0) inked.push([amount, i]);
    }
    inked.sort(([a], [b]) => b - a);
    const strongest = inked.slice(0, Math.max(TEXT.strongestPixels, Math.ceil(inked.length * TEXT.strongest)));
    const average = (c) => strongest.reduce((sum, [, i]) => sum + channel(pixels, i, c), 0) / Math.max(strongest.length, 1);
    return { amount: inked.reduce((sum, [amount]) => sum + amount, 0), color: [0, 1, 2, 3].map(average) };
}

/** How much of what is not background lies within the bounds of texts. */
export function textShare({ pixels, texts, background, width, height }) {
    const isText = new Uint8Array(width * height);
    for (const { bounds } of texts) for (const i of pixelsOf(bounds, { width, height })) isText[i] = 1;
    let [content, ofTexts] = [0, 0];
    for (let i = 0; i < isText.length; i++) {
        if (!differs(pixels, i, background, 0)) continue;
        content++;
        ofTexts += isText[i];
    }
    return content > 0 ? ofTexts / content : 0;
}

function* pixelsOf([x, y, w, h], { width, height }) {
    const right = Math.min(Math.ceil(x + w) + TEXT.margin, width);
    const bottom = Math.min(Math.ceil(y + h) + TEXT.margin, height);
    for (let row = Math.max(Math.floor(y) - TEXT.margin, 0); row < bottom; row++) {
        for (let column = Math.max(Math.floor(x) - TEXT.margin, 0); column < right; column++) yield row * width + column;
    }
}

/** With alpha multiplied in, since the color of a transparent pixel does not show. */
function channel(pixels, i, c) {
    const alpha = pixels[i * 4 + 3];
    return c === 3 || alpha === 255 ? pixels[i * 4 + c] : (pixels[i * 4 + c] * alpha) / 255;
}

/** Whether pixel j of `b` is off from pixel i of `a`, or from everything between those of `a` and `other`. */
export function differs(a, i, b, j, other = a) {
    for (let c = 0; c < 4; c++) {
        const [first, second, value] = [channel(a, i, c), channel(other, i, c), channel(b, j, c)];
        if (value < Math.min(first, second) - LIMIT.tolerance) return true;
        if (value > Math.max(first, second) + LIMIT.tolerance) return true;
    }
    return false;
}

function hasOneColor(pixels) {
    for (let i = 4; i < pixels.length; i++) if (pixels[i] !== pixels[i % 4]) return false;
    return true;
}

/**
 * Pictures that must not pass as `shot`, as `[what it is, picture]`. All of them claim to have the right texts, as a
 * port with such a mistake would.
 *
 * @param {Shot} shot - of PixiJS
 */
export function impostors(shot) {
    const { width, height, background, pixels, plain, texts, nodes = [] } = shot;
    const filled = new Uint8ClampedArray(pixels.length);
    for (let i = 0; i < filled.length; i++) filled[i] = background[i % 4];
    const found = [['an empty picture', { ...shot, pixels: filled, plain: plain && filled }]];
    // Pictures of a whole page end here. Their texts are not known.
    if (!plain) return found;
    const areas = texts.map(({ bounds }) => [...pixelsOf(bounds, { width, height })]);
    if (texts.some(({ bounds }) => inkOf(shot, bounds).amount > 0)) {
        found.push(['the picture without its texts', { ...shot, pixels: plain }]);
        const noisy = pixels.slice();
        for (const i of areas.flat()) noisy.set([(i * 37) & 255, (i * 101) & 255, (i * 29) & 255, 255], i * 4);
        found.push(['a picture with noise instead of the texts', { ...shot, pixels: noisy }]);
    }
    const behind = new Set(areas.flat().filter((i) => differs(plain, i, background, 0)));
    // An object that a text only touches is not behind it, and a corner that is missing may be small enough to pass.
    const isBehind = ({ runs }) => {
        const pixels = [...pixelsOfRuns(runs)];
        const covered = pixels.filter((i) => behind.has(i)).length;
        return covered >= LIMIT.nodePixels && covered > pixels.length * LIMIT.nodeShare;
    };
    if (behind.size > allowedOf(contentOf(plain, background)) || nodes.some(isBehind)) {
        const [without, withoutPlain] = [pixels.slice(), plain.slice()];
        for (const i of behind) {
            if (!differs(pixels, i, plain, i)) without.set(background, i * 4);
            withoutPlain.set(background, i * 4);
        }
        found.push(['a picture without what is behind the texts', { ...shot, pixels: without, plain: withoutPlain }]);
    }
    return found;
}
