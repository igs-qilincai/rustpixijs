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
    /** whose average color may differ by this. */
    color: 40,
    /** The same for what they change, once both change as much. Only for texts of one color, */
    hue: 5,
    /** and only if the channels of what is behind these pixels vary by at most this. Otherwise the hue depends on them. */
    behind: 32,
    /** How much of the ink may lie elsewhere, after a blur of 3 × 3 pixels and with the best of all shifts */
    shape: 0.12,
    /** by up to so many pixels. */
    shift: 2,
    margin: 2,
};
/** What `describeTexts` in page/pixi.js says about a text, apart from its bounds. */
const PROPERTIES = ['text', 'font', 'size', 'lines', 'fill', 'stroke', 'shadow', 'tags', 'alpha', 'tint'];
/** What CSS defines the names of font weights as. The last two are relative to the weight of a canvas, which is 400. */
const WEIGHTS = { normal: 400, bold: 700, lighter: 100, bolder: 700 };
/** Between numbers that are equal, but come from other types. */
const ROUNDING = 1e-3;

/**
 * @typedef {object} Shot
 * @property {number} width
 * @property {number} height
 * @property {Uint8ClampedArray} pixels - RGBA, not premultiplied
 * @property {Uint8ClampedArray} plain - the same without any texts
 * @property {object[]} texts - as `describeTexts` in page/pixi.js returns them. `padding` only counts in those of PixiJS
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
    if (!candidate.plain) return { failures: [...failures, 'the picture without texts is missing'], ...nothing };
    const isText = new Uint8Array(width * height);
    compareTexts({ reference, candidate, isText, failures });

    const complete = compareRegion(reference, [reference.pixels, candidate.pixels, alternative?.pixels], isText);
    // Nothing is left out here. What texts hide or surround shows in this picture.
    const plain = compareRegion(reference, [reference.plain, candidate.plain, alternative?.plain]);
    if (hasOneColor(candidate.plain) && !hasOneColor(reference.plain)) plain.failures.push('it has only one color');
    plain.failures = plain.failures.map((failure) => `without texts: ${failure}`);
    const results = [complete, plain];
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

/** Rasterizers differ, so texts are compared by what they are, and by how much of which color they add where. */
function compareTexts({ reference, candidate, isText, failures }) {
    const count = Math.max(reference.texts.length, candidate.texts.length);
    for (let i = 0; i < count; i++) {
        const [expected, found] = [reference.texts[i], candidate.texts[i]];
        if (!expected || !found) {
            const { text } = expected ?? found;
            failures.push(`text ${i} (${JSON.stringify(text)}) is ${expected ? 'missing' : 'not in PixiJS'}`);
            continue;
        }
        const fail = (problem) => failures.push(`text ${i} (${JSON.stringify(expected.text.slice(0, 30))}): ${problem}`);
        for (const key of PROPERTIES) {
            const [is, isNot] = [found[key], expected[key]].map((value) => JSON.stringify(value ?? null));
            const same = key === 'font' ? isSameFont(found.font, expected.font) : isSame(found[key], expected[key]);
            if (!same) fail(`${key} is ${is}, not ${isNot}`);
        }
        const [a, b] = [expected.bounds, found.bounds];
        for (const axis of [0, 1]) {
            if (Math.abs(a[axis] - b[axis]) > TEXT.position) fail(`${'xy'[axis]} is ${b[axis]}, not ${a[axis]}`);
            if (Math.abs(a[axis + 2] - b[axis + 2]) > a[axis + 2] * TEXT.size) {
                fail(`${['width', 'height'][axis]} is ${b[axis + 2]}, not ${a[axis + 2]}`);
            }
        }
        const { ink, colors, color, hue, shape } = compareInk(reference, candidate, expected, found);
        if (Math.abs(ink - 1) > TEXT.ink) fail(`has ${Math.round(ink * 100)} % of the ink`);
        if (color > TEXT.color) {
            const [is, isNot] = colors.map((channels) => channels.map(Math.round).join(' '));
            fail(`its color is ${is}, not ${isNot}`);
        }
        if (hue > TEXT.hue) fail(`its hue is off by ${Math.round(hue)}`);
        if (shape > TEXT.shape) fail(`${Math.round(shape * 100)} % of the ink is elsewhere`);
        for (const { bounds } of [expected, found]) {
            for (const j of pixelsOf({ bounds, padding: expected.padding }, reference)) isText[j] = 1;
        }
    }
}

/** Fonts are written like `Arial, sans-serif 700 italic`. Only the weight has several spellings. */
function isSameFont(a, b) {
    const [first, second] = [a, b].map((font) => {
        return font?.replace(/\S+(?= \S+$)/, (weight) => WEIGHTS[weight] ?? weight);
    });
    return isSame(first, second);
}

/** Whether two values from JSON are the same. What is missing is null. */
function isSame(a, b) {
    if (typeof a === 'number' && typeof b === 'number') return Math.abs(a - b) <= ROUNDING * Math.max(1, Math.abs(b));
    if (!a || !b || typeof a !== 'object' || typeof b !== 'object') return (a ?? null) === (b ?? null);
    return [...new Set([...Object.keys(a), ...Object.keys(b)])].every((key) => isSame(a[key], b[key]));
}

/**
 * Compares how a text looks.
 *
 * @returns `ink`: that of the candidate as a share of that of the reference. `color`: by how much a channel differs.
 * `colors`: those of the candidate and of the reference. `hue`: by how much a channel differs apart from the strength,
 * which depends on the rasterizer. `shape`: how much of the ink lies elsewhere, from 0 to 1
 */
export function compareInk(reference, candidate, expected, found = expected) {
    const { padding } = expected;
    const [a, b] = [inkOf(reference, expected), inkOf(candidate, { bounds: found.bounds, padding })];
    const color = Math.max(...a.color.map((value, c) => Math.abs(value - b.color[c])));
    const ink = a.amount > 0 ? b.amount / a.amount : 1 + b.amount;
    // With several colors, the strongest pixels of the two sides may have different ones.
    const hasHue = typeof expected.fill === 'string' && !expected.tags && a.behind <= TEXT.behind;
    const hue = hasHue ? hueDistance(a.change, b.change) : 0;
    // Both within the same pixels, so that a shift counts as one.
    const shape = shapeDistance(a.map, inkOf(candidate, expected).map);
    return { ink, color, colors: [b.color, a.color], hue, shape };
}

function hueDistance(expected, found) {
    const product = (a, b) => a.reduce((sum, value, c) => sum + value * b[c], 0);
    const factor = product(expected, found) / (product(found, found) || 1);
    return Math.max(...expected.map((value, c) => Math.abs(value - found[c] * factor)));
}

/**
 * What a text adds to the pixels within its bounds: `map` has the largest change of each, and `amount` is their sum.
 * For those that change most, which are the ones inside of strokes, `color` is the average color, and `change` that by
 * how much each channel changes. `behind` is how far apart the colors behind them are.
 */
export function inkOf({ pixels, plain, width, height }, text) {
    const { left, top, right, bottom } = areaOf(text, { width, height });
    const map = { width: Math.max(right - left, 0), height: Math.max(bottom - top, 0) };
    map.values = new Float64Array(map.width * map.height);
    const inked = [];
    for (let j = 0; j < map.values.length; j++) {
        const i = (top + Math.floor(j / map.width)) * width + left + (j % map.width);
        let amount = 0;
        for (let c = 0; c < 4; c++) amount = Math.max(amount, Math.abs(channel(pixels, i, c) - channel(plain, i, c)));
        map.values[j] = amount;
        if (amount > 0) inked.push([amount, i]);
    }
    inked.sort(([a], [b]) => b - a);
    const strongest = inked.slice(0, Math.max(TEXT.strongestPixels, Math.ceil(inked.length * TEXT.strongest)));
    const averageOf = (shot) => [0, 1, 2, 3].map((c) => {
        return strongest.reduce((sum, [, i]) => sum + channel(shot, i, c), 0) / Math.max(strongest.length, 1);
    });
    const [color, before] = [pixels, plain].map(averageOf);
    const change = color.map((value, c) => value - before[c]);
    const behind = Math.max(...[0, 1, 2, 3].map((c) => {
        const [low, high] = strongest.reduce(([low, high], [, i]) => {
            const value = channel(plain, i, c);
            return [Math.min(low, value), Math.max(high, value)];
        }, [255, 0]);
        return high - low;
    }));
    return { amount: inked.reduce((sum, [amount]) => sum + amount, 0), color, change, behind, map };
}

/** Half of the sum of all differences between two maps, each as shares of its ink. */
function shapeDistance(a, b) {
    const { width, height } = a;
    const [left, right] = [a, b].map(blur);
    let best = Infinity;
    for (let dy = -TEXT.shift; dy <= TEXT.shift; dy++) {
        for (let dx = -TEXT.shift; dx <= TEXT.shift; dx++) {
            let sum = 0;
            for (let y = 0; y < height; y++) {
                const isRow = y + dy >= 0 && y + dy < height;
                for (let x = 0; x < width; x++) {
                    const isInside = isRow && x + dx >= 0 && x + dx < width;
                    sum += Math.abs(left[y * width + x] - (isInside ? right[(y + dy) * width + x + dx] : 0));
                }
            }
            best = Math.min(best, sum / 2);
        }
    }
    return best;
}

/** Averages 3 × 3 pixels, and divides by the sum of all. */
function blur({ values, width, height }) {
    const total = values.reduce((sum, value) => sum + value, 0) || 1;
    const blurred = new Float64Array(values.length);
    for (let y = 0; y < height; y++) {
        for (let x = 0; x < width; x++) {
            const share = values[y * width + x] / total / 9;
            if (share === 0) continue;
            for (let row = Math.max(y - 1, 0); row <= Math.min(y + 1, height - 1); row++) {
                for (let column = Math.max(x - 1, 0); column <= Math.min(x + 1, width - 1); column++) {
                    blurred[row * width + column] += share;
                }
            }
        }
    }
    return blurred;
}

/** How much of what is not background lies within the bounds of texts. */
export function textShare({ pixels, texts, background, width, height }) {
    const isText = new Uint8Array(width * height);
    for (const text of texts) for (const i of pixelsOf(text, { width, height })) isText[i] = 1;
    let [content, ofTexts] = [0, 0];
    for (let i = 0; i < isText.length; i++) {
        if (!differs(pixels, i, background, 0)) continue;
        content++;
        ofTexts += isText[i];
    }
    return content > 0 ? ofTexts / content : 0;
}

/** The pixels that a text may change: its bounds, and what filters add around them. */
function areaOf({ bounds: [x, y, w, h], padding = 0 }, { width, height }) {
    const margin = TEXT.margin + padding;
    return {
        left: Math.max(Math.floor(x - margin), 0),
        top: Math.max(Math.floor(y - margin), 0),
        right: Math.min(Math.ceil(x + w + margin), width),
        bottom: Math.min(Math.ceil(y + h + margin), height),
    };
}

function* pixelsOf(text, { width, height }) {
    const { left, top, right, bottom } = areaOf(text, { width, height });
    for (let row = top; row < bottom; row++) for (let column = left; column < right; column++) yield row * width + column;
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

/** As much ink of the same color, but other letters. */
function mirrorTexts({ width, height, pixels, plain, texts }) {
    const mirrored = plain.slice();
    for (const text of texts) {
        const { left, right } = areaOf(text, { width, height });
        for (const i of pixelsOf(text, { width, height })) {
            const from = i - 2 * (i % width) + left + right - 1;
            if (differs(pixels, from, plain, from)) mirrored.set(pixels.subarray(from * 4, from * 4 + 4), i * 4);
        }
    }
    return mirrored;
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
    const found = [['an empty picture', { ...shot, pixels: filled, plain: filled }]];
    const areas = texts.map((text) => [...pixelsOf(text, { width, height })]);
    if (texts.some((text) => inkOf(shot, text).amount > 0)) {
        found.push(['the picture without its texts', { ...shot, pixels: plain }]);
        const noisy = pixels.slice();
        for (const i of areas.flat()) noisy.set([(i * 37) & 255, (i * 101) & 255, (i * 29) & 255, 255], i * 4);
        found.push(['a picture with noise instead of the texts', { ...shot, pixels: noisy }]);
        found.push(['a picture with mirrored texts', { ...shot, pixels: mirrorTexts(shot) }]);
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
