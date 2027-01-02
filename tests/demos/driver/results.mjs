// The pictures below target/demos, and what else has to be right about a run before they count.

import { createHash } from 'node:crypto';
import { existsSync } from 'node:fs';
import { mkdir, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { basename, join, relative } from 'node:path';
import { deflateSync, inflateSync } from 'node:zlib';

import { pageShot } from './capture.mjs';
import { compare, compareInk, referencesOf } from './compare.mjs';
import { picturesOf } from './inspect.mjs';
import { HERE, OUTPUT } from './paths.mjs';
import { decodePng, encodePng } from './png.mjs';
import { packRuns, unpackRuns } from './runs.mjs';
import { RPIXI } from './server.mjs';

/** What has to draw a cell. */
export const BACKEND_OF = { p_gpu: 'webgpu', p_gl: 'webgl2', r_gpu: 'webgpu', r_gl: 'webgl2', r_n: 'metal' };

export function directoryOf(cell, demo, { output = OUTPUT, copies = 1 } = {}) {
    const side = cell.startsWith('p') ? 'pixi' : 'rpixi';
    return join(output, copies === 1 ? side : `${side}-${copies}`, cell, demo.id);
}

/**
 * Writes the files that README.md lists.
 *
 * @param result.errors - whatever is wrong with the run. Its pictures do not count then
 * @param result.build - tells whether the pictures are out of date
 */
export async function store(directory, { shots, errors, backends, build, svgs = [] }) {
    await rm(directory, { recursive: true, force: true });
    await mkdir(directory, { recursive: true });
    for (const { step, background, texts, place, nodes, unmeasured, page, plain, asChrome, ...picture } of shots) {
        const base = join(directory, String(step));
        await writeFile(`${base}.png`, encodePng(picture));
        await writeFile(`${base}.json`, JSON.stringify({ background, texts, place, unmeasured }, null, 1));
        const others = { plain, 'as-chrome': asChrome, page: page?.pixels, 'page-plain': page?.plain };
        for (const [name, pixels] of Object.entries(others)) {
            const { width, height } = name.startsWith('page') ? page ?? picture : picture;
            if (pixels) await writeFile(`${base}-${name}.png`, encodePng({ width, height, pixels }));
        }
        if (nodes) await writeFile(`${base}-nodes.bin`, encodeNodes(nodes));
    }
    const pictures = svgs.map(async ({ file, resolution, ...picture }) => {
        const png = encodePng(picture);
        const name = `${basename(file)}.png`;
        await writeFile(join(directory, name), png);
        return { file, picture: name, resolution, hash: createHash('sha256').update(png).digest('hex') };
    });
    const result = { errors, backend: backends.join(' '), build, svgs: await Promise.all(pictures) };
    await writeFile(join(directory, 'result.json'), JSON.stringify(result, null, 1));
}

/** A line of JSON with the names, and then the runs. */
function encodeNodes(nodes) {
    const names = `${JSON.stringify(nodes.map(({ name }) => name))}\n`;
    const packed = packRuns(nodes.map(({ runs }) => runs));
    return deflateSync(Buffer.concat([Buffer.from(names), Buffer.from(packed.buffer)]));
}

function decodeNodes(data) {
    const all = inflateSync(data);
    const start = all.indexOf('\n') + 1;
    const runs = unpackRuns(new Uint32Array(Uint8Array.from(all.subarray(start)).buffer));
    return JSON.parse(all.toString('utf8', 0, start)).map((name, i) => ({ name, runs: runs[i] }));
}

/** Identifies what draws a demo with PixiJS, apart from the pinned packages and Chrome. */
export async function pixiBuild(manifest, demo, page = join(HERE, 'page')) {
    // How many copies there are does not matter for the pictures.
    const { copies, light, copies_failed: _, ...entry } = demo;
    return hash([JSON.stringify([entry, manifest.patch, manifest.font]), ...(await contentsOf(page))]);
}

/** Identifies the web build of rpixi. */
export async function rpixiBuild(directory = RPIXI) {
    return hash(await contentsOf(directory));
}

function hash(parts) {
    const all = createHash('sha256');
    for (const part of parts) all.update(createHash('sha256').update(part).digest());
    return all.digest('hex').slice(0, 16);
}

async function contentsOf(directory) {
    const entries = await readdir(directory, { recursive: true, withFileTypes: true });
    const files = entries.filter((entry) => entry.isFile()).map((entry) => join(entry.parentPath, entry.name));
    const parts = files.sort().map(async (file) => [relative(directory, file), await readFile(file)]);
    return (await Promise.all(parts)).flat();
}

async function readShot(directory, step, { hasPage, hasNodes }) {
    const base = join(directory, String(step));
    const picture = async (end) => decodePng(await readFile(`${base}${end}.png`));
    const shot = { ...(await picture('')), ...JSON.parse(await readFile(`${base}.json`, 'utf8')) };
    shot.plain = (await picture('-plain')).pixels;
    if (hasPage) {
        shot.page = pageShot(await picture('-page'), shot);
        shot.page.plain = (await picture('-page-plain')).pixels;
    }
    if (hasNodes) shot.nodes = decodeNodes(await readFile(`${base}-nodes.bin`));
    return shot;
}

/**
 * Compares the stored pictures of one cell of rpixi with those of PixiJS.
 *
 * @param options.builds - `{ pixi, rpixi, desktop }`: the builds that the pictures have to come from
 * @returns `{ verdict: 'passed' | 'failed' | 'not ported', problems, notes }`
 */
export async function judge(demo, cell, { builds, output = OUTPUT }) {
    const references = referencesOf(demo, cell);
    const directories = [...references, cell].map((name) => directoryOf(name, demo, { output }));
    const candidate = directories.at(-1);
    if (directories.slice(0, -1).some((directory) => !existsSync(directory))) {
        throw new Error(`there are no pictures of PixiJS for ${demo.id}; run the command pixi first`);
    }
    if (!existsSync(candidate)) return { verdict: 'not ported', problems: [], notes: [] };
    const problems = await problemsOf(candidate, cell, cell === 'r_n' ? builds.desktop : builds.rpixi);
    for (const [i, name] of references.entries()) {
        const found = await problemsOf(directories[i], name, builds.pixi);
        problems.push(...found.map((text) => `PixiJS, ${name}: ${text}`));
    }
    if (cell === 'r_n' && demo.rasterized) problems.push(...(await svgProblems(candidate, directories[0])));
    // The desktop screenshot demo draws a decoded PNG sprite in place of HTML.
    const hasPage = demo.page && (cell !== 'r_n' || demo.id === 'misc_screen-shot');
    const notes = [];
    for (const step of demo.shots) {
        let shots;
        try {
            const read = (directory) => readShot(directory, step, { hasPage, hasNodes: directory !== candidate });
            shots = await Promise.all(directories.map(read));
        } catch (error) {
            const isMissing = error.code === 'ENOENT';
            problems.push(`step ${step}: ${isMissing ? `${relative(output, error.path)} is missing` : error.message}`);
            continue;
        }
        const drawn = shots.pop();
        const asChrome = join(directories[0], `${step}-as-chrome.png`);
        if (existsSync(asChrome)) notes.push(`step ${step}, ${inkNote(shots[0], drawn, decodePng(await readFile(asChrome)))}`);
        for (const [name] of picturesOf(demo, shots[0])) {
            if (name === 'page' && !hasPage) continue;
            const [found, reference, alternative] = [drawn, ...shots].map((shot) => (name === 'page' ? shot.page : shot));
            const { failures } = compare(reference, found, alternative);
            problems.push(...failures.map((failure) => `step ${step}, ${name}: ${failure}`));
        }
    }
    return { verdict: problems.length > 0 ? 'failed' : 'passed', problems, notes };
}

/** Does not decide about anything, since rpixi draws glyphs of every color alike. */
function inkNote(reference, drawn, { pixels }) {
    const found = reference.texts.map((text, i) => {
        const { ink } = compareInk({ ...reference, pixels }, drawn, text, drawn.texts[i]);
        return `${Math.round(ink * 100)} % ${JSON.stringify(text.text.slice(0, 30))}`;
    });
    return `ink compared to that of Chrome without the correction: ${found.join(', ')}`;
}

/** Edges of resvg and of Chrome differ, so the desktop has to be given the textures of Chrome for these pictures. */
async function svgProblems(candidate, reference) {
    const read = async (directory) => JSON.parse(await readFile(join(directory, 'result.json'), 'utf8')).svgs ?? [];
    try {
        const [used, expected] = await Promise.all([candidate, reference].map(read));
        const isUsed = ({ file, hash }) => used.some((svg) => svg.file === file && svg.hash === hash);
        if (expected.length === 0) return ['PixiJS has no texture of an SVG file'];
        return expected.filter((svg) => !isUsed(svg)).map(({ file }) => `it does not draw ${file} as Chrome rasterized it`);
    } catch (error) {
        return [error.message];
    }
}

/** What is wrong with a run, whatever its pictures show. */
async function problemsOf(directory, cell, build) {
    let result;
    try {
        result = JSON.parse(await readFile(join(directory, 'result.json'), 'utf8'));
    } catch (error) {
        return [`result.json cannot be read: ${error.message}`];
    }
    const problems = Array.isArray(result.errors) ? result.errors.map(String) : ['result.json does not list the errors'];
    if (result.backend !== BACKEND_OF[cell]) problems.push(`drawn with ${result.backend}, not ${BACKEND_OF[cell]}`);
    if (!result.build) problems.push('result.json does not name the build');
    else if (build && result.build !== build) problems.push('drawn by another build; draw it again');
    return problems;
}
