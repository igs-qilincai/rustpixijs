// Checks what one run of a demo with PixiJS shows, apart from the comparison of two runs.

import { readFile } from 'node:fs/promises';
import { join } from 'node:path';

import { compare, impostors } from './compare.mjs';
import { coverage } from './fonts.mjs';
import { REFERENCE } from './paths.mjs';
import { remoteFile } from './server.mjs';

/** The font of the page for emoji; see page/takeover.js. */
const EMOJI = 'Noto Color Emoji';

/** Shortens the order of every step to `1 gsap draw | 31 draw`: what holds from which step on. */
export function summarizeOrder(order) {
    return order
        .map((names, i) => [i + 1, names])
        .filter(([, names], i) => names !== order[i - 1])
        .map((entry) => entry.join(' ').trim())
        .join(' | ');
}

/** The pictures of a shot that rpixi will be compared with. */
export function picturesOf(demo, shot) {
    const pictures = [];
    if (demo.page) pictures.push(['page', shot.page]);
    if (!demo.page || demo.r_n !== 'n/a') pictures.push(['canvas', shot]);
    return pictures;
}

/** Returns what is wrong with the result of `capture`. */
export async function inspect(manifest, demo, result) {
    const problems = [...result.errors];
    if (problems.length > 0) return problems;
    const { report, remote, shots, svgs } = result;

    const missing = remote.filter(({ file }) => !file).map(({ url }) => url);
    if (missing.length > 0) problems.push(`files are missing: ${[...new Set(missing)].join(' ')}`);
    const loaded = [...new Set(remote.map(({ file }) => file).filter((file) => file && file !== 'webfont.js'))].sort();
    // The browser loads the images of CSS cursors when it needs them. They are in no picture.
    const isCursor = (file) => demo.cursors?.includes(file);
    const expected = demo.assets.filter((file) => !isCursor(file)).sort();
    if (loaded.filter((file) => !isCursor(file)).join() !== expected.join()) {
        problems.push(`it loads ${loaded.join(' ') || 'nothing'}`);
    }

    const rasterized = svgs?.map(({ file }) => file).sort().join(' ');
    if (svgs && rasterized !== (demo.rasterized ?? []).join(' ')) problems.push(`it rasterizes ${rasterized || 'nothing'}`);

    const size = demo.size ?? [1280, 720];
    if (report.size.join() !== size.join()) problems.push(`the canvas has ${report.size.join(' × ')} pixels`);
    problems.push(...(await checkGlyphs(manifest, demo, report)));
    if (demo.gsap) {
        const order = summarizeOrder(result.order);
        if (order !== demo.gsap) problems.push(`the order of updates is ${JSON.stringify(order)}`);
    }

    return [...problems, ...inspectShots(demo, shots)];
}

/** Checks that the pictures pass for themselves, and that pictures with known mistakes do not. */
function inspectShots(demo, shots, alternatives = []) {
    const problems = [];
    shots.forEach((shot, i) => {
        for (const [name, picture] of picturesOf(demo, shot)) {
            const pick = (other) => (name === 'page' ? other?.page : other);
            const problem = (text) => problems.push(`step ${shot.step}, ${name}: ${text}`);
            const { failures } = compare(picture, picture, pick(alternatives[i]));
            if (failures.length > 0) problem(failures.join('; '));
            const wrong = impostors(picture);
            const previous = shots[i - 1];
            if (previous) wrong.push([`the picture of step ${previous.step}`, pick(previous)]);
            for (const [what, candidate] of wrong) {
                const { failures } = compare(picture, candidate, pick(alternatives[i]));
                if (failures.length === 0) problem(`${what} would pass`);
            }
        }
    });
    return problems;
}

/**
 * Checks the range that R-GL is compared with, since a large difference between the backends could hide mistakes.
 *
 * @param onWebGl - the shots of a run without errors, as `onWebGpu`
 * @returns `problems`, and in `notes` where the backends themselves differ by more than rpixi may
 */
export function inspectPair(demo, onWebGl, onWebGpu) {
    if (onWebGl.length !== onWebGpu.length) return { problems: [], notes: [] };
    const problems = inspectShots(demo, onWebGl, onWebGpu).map((text) => `with both backends, ${text}`);
    const notes = onWebGl.flatMap((shot, i) => picturesOf(demo, shot).flatMap(([name, picture]) => {
        const { failures } = compare(picture, name === 'page' ? onWebGpu[i].page : onWebGpu[i]);
        return failures.map((text) => `step ${shot.step}, ${name}: WebGPU differs from WebGL: ${text}`);
    }));
    return { problems, notes };
}

/** Characters without a glyph are drawn with a font of the system, which differs between machines. */
async function checkGlyphs(manifest, demo, { faces, glyphs }) {
    const problems = [];
    const used = new Set();
    const isEmoji = await coverageOf(findFont(manifest, EMOJI).faces);
    for (const [family, characters] of Object.entries(glyphs)) {
        // Names of CSS fonts ignore the case, and PixiJS relies on it.
        const isFamily = ([name]) => name.toLowerCase() === family.toLowerCase();
        const own = faces.filter(isFamily).map(([, url]) => ({ file: remoteFile(url) }));
        const listed = findFont(manifest, family);
        if (listed) used.add(family);
        else if (own.length === 0) problems.push(`it uses the unknown font ${family}`);
        const has = await coverageOf(listed?.faces ?? own);
        const others = [...characters].filter((c) => c > ' ' && !has(c.codePointAt(0)));
        const lacking = others.filter((c) => !isEmoji(c.codePointAt(0)));
        if (others.length > lacking.length) used.add(EMOJI);
        if (lacking.length > 0) problems.push(`${family} has no glyph for ${lacking.join(' ')}`);
    }
    const found = [...used].sort().join(', ');
    if (found !== [...demo.fonts].sort().join(', ')) problems.push(`it uses the fonts ${found || 'of its own'}`);
    return problems;
}

function findFont(manifest, family) {
    return manifest.font.find(({ families }) => families.includes(family));
}

async function coverageOf(faces) {
    const lookups = await Promise.all(
        faces.map(async ({ file, range }) => {
            const data = await readFile(join(REFERENCE, file));
            const has = coverage(data);
            if (!range) return has;
            const [first, last] = range
                .slice('U+'.length)
                .split('-')
                .map((digits) => Number.parseInt(digits, 16));
            return (code) => first <= code && code <= last && has(code);
        }),
    );
    return (code) => lookups.some((has) => has(code));
}
