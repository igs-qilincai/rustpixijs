// demos.toml, and how it has to match the upstream directories.

import { existsSync, readdirSync, statSync } from 'node:fs';
import { readFile } from 'node:fs/promises';
import { basename, dirname, join, posix } from 'node:path';

import { applyPatch } from './patches.mjs';
import { REFERENCE, ROOT } from './paths.mjs';
import { parseToml } from './toml.mjs';

export const PIXI_CELLS = ['p_gpu', 'p_gl'];
export const RPIXI_CELLS = ['r_gpu', 'r_gl', 'r_n'];
/** How often a demo can run at once in the performance measurement. */
export const COPIES = [1, 4, 16, 64, 256];
/** The cells that the user agreed to leave out. Others need the same consent before they are added here. */
const AGREED = ['dom-container_html_text-area r_n', 'html-source_interactive_form r_n'];
/** What PixiJS draws wrong on WebGPU, and how to recognize the demos with it. */
const WRONG_ON_WEBGPU = [
    ['shadow', /\bDropShadowFilter\b/],
    ['soft-light', /['"]soft-light['"]/],
];
const BACKENDS = { p_gpu: 'webgpu', p_gl: 'webgl2' };

/** Where demos are, and which part of the website shows them. */
const DIRECTORIES = {
    examples: 'pixijs/examples',
    docs: ['pixijs/src/__docs__/examples', 'pixijs/src/scene/__docs__/examples'],
    site: 'pixijs-site/blog/examples',
};
const NOT_DEMOS = ['assets', 'shared'];
export const GROUPS = ['objects', 'content', 'effects'];

const MILESTONES = ['M1', 'M2', 'M3', 'M4', 'M5', 'M6a', 'M6b', 'M8', 'M9', 'common'];
const KEYS = {
    id: 'string',
    source: 'string',
    group: 'string',
    kind: 'string',
    features: 'list',
    packages: 'list',
    assets: 'list',
    fonts: 'list',
    shots: 'list',
    input: 'list',
    enlarge: 'string',
    p_gpu: 'string',
    p_gl: 'string',
    r_gpu: 'string',
    r_gl: 'string',
    r_n: 'string',
};
const OPTIONAL = {
    adapted: 'string',
    not_applicable: 'string',
    unsupported: 'string',
    enlarge_reason: 'string',
    gsap: 'string',
    measure: 'list',
    size: 'list',
    page: 'boolean',
    patched: 'boolean',
    wrong_on_webgpu: 'string',
    copies: 'number',
    light: 'boolean',
    copies_failed: 'list',
    cursors: 'list',
    rasterized: 'list',
    origin: 'string',
    note: 'string',
    decision: 'string',
    waiting: 'string',
};

export const MANIFEST = join(ROOT, 'tests/demos.toml');

export async function readManifest() {
    return parseToml(await readFile(MANIFEST, 'utf8'));
}

/** All demos upstream has, as `{ id, source, origin }`. The source is relative to `reference`. */
export function upstreamDemos() {
    return Object.entries(DIRECTORIES).flatMap(([origin, directories]) =>
        [directories].flat().flatMap((directory) =>
            readdirSync(join(REFERENCE, directory), { withFileTypes: true }).flatMap((entry) => {
                if (NOT_DEMOS.includes(entry.name)) return [];
                const path = `${directory}/${entry.name}`;
                if (entry.isFile()) {
                    return /\.ts$/.test(entry.name) ? [{ id: basename(path, '.ts'), source: path, origin }] : [];
                }
                const main = ['index.ts', 'index.js'].find((name) => existsSync(join(REFERENCE, path, name)));
                return main ? [{ id: entry.name, source: `${path}/${main}`, origin }] : [];
            }),
        ),
    );
}

/** Returns what is wrong with the list. */
export async function checkManifest(manifest) {
    const problems = [];
    const upstream = new Map(upstreamDemos().map((demo) => [demo.id, demo]));
    const seen = new Set();
    for (const demo of manifest.demo) {
        const report = (message) => problems.push(`${demo.id ?? 'a demo without id'}: ${message}`);
        checkKeys(demo, report);
        if (seen.has(demo.id)) report('is listed twice');
        seen.add(demo.id);
        const original = upstream.get(demo.id);
        if (!original) {
            report('does not exist upstream');
            continue;
        }
        if (original.source !== demo.source) report(`source is ${original.source}`);
        checkCells(demo, report);
        checkSteps(demo, report);
        checkCopies(demo, report);
        for (const feature of demo.features ?? []) {
            const [milestone, what] = feature.split(': ');
            if (!MILESTONES.includes(milestone) || !what) report(`feature ${JSON.stringify(feature)} has no milestone`);
        }
        await checkFiles(demo, manifest, report);
    }
    for (const patch of manifest.patch) {
        try {
            applyPatch(patch, await readFile(join(REFERENCE, patch.file), 'utf8'));
        } catch (error) {
            problems.push(`patch: ${error.message}`);
        }
    }
    for (const id of upstream.keys()) if (!seen.has(id)) problems.push(`${id}: is missing in demos.toml`);
    return problems;
}

function checkKeys(demo, report) {
    const typeOf = (value) => (Array.isArray(value) ? 'list' : typeof value);
    for (const [key, type] of Object.entries(KEYS)) {
        if (demo[key] === undefined) report(`${key} is missing`);
        else if (typeOf(demo[key]) !== type || demo[key] === '') report(`${key} is not a ${type}`);
    }
    for (const [key, value] of Object.entries(demo)) {
        if (!KEYS[key] && typeOf(value) !== OPTIONAL[key]) report(`${key} is unknown or has the wrong type`);
    }
    if (!GROUPS.includes(demo.group)) report(`group has to be one of ${GROUPS.join(', ')}`);
    if (!['static', 'animated', 'interactive'].includes(demo.kind)) report(`unknown kind ${demo.kind}`);
}

function checkCells(demo, report) {
    for (const cell of PIXI_CELLS) {
        if (!['run', 'unsupported'].includes(demo[cell])) report(`${cell} is neither run nor unsupported`);
    }
    const cells = RPIXI_CELLS.map((cell) => demo[cell]);
    for (const cell of cells) if (!['full', 'adapted', 'n/a'].includes(cell)) report(`unknown state ${cell}`);
    for (const cell of RPIXI_CELLS) {
        const isAgreed = AGREED.includes(`${demo.id} ${cell}`);
        if (demo[cell] === 'n/a' && !isAgreed) report(`${cell} is n/a without the consent of the user`);
    }
    const needsReason = (key, isNeeded) => {
        if (isNeeded === (demo[key] !== undefined)) return;
        report(isNeeded ? `${key} has to give the reason` : `${key} is of no use`);
    };
    needsReason('unsupported', PIXI_CELLS.some((cell) => demo[cell] === 'unsupported'));
    needsReason('adapted', cells.includes('adapted'));
    needsReason('not_applicable', cells.includes('n/a'));
    if (demo.p_gpu === 'unsupported' && demo.p_gl === 'unsupported') report('PixiJS cannot draw it at all');
    if (demo.p_gpu === 'unsupported' && demo.patched) report('is patched for a backend that does not run');
    const evidence = demo.unsupported?.match(/^(\S+?)(?::\d+)?: /)?.[1];
    if (demo.unsupported && !(evidence && existsSync(join(REFERENCE, 'pixijs', evidence)))) {
        report('unsupported has to begin with the upstream file that shows it');
    }
}

function checkSteps(demo, report) {
    const { shots = [], input = [], kind, measure } = demo;
    const isRising = (list) => list.every((value, i) => Number.isInteger(value) && value > (list[i - 1] ?? 0));
    if (shots.length === 0 || !isRising(shots)) report('shots have to be rising step numbers from 1');
    if (kind === 'static' && (shots.length !== 1 || input.length > 0)) report('a static demo has one shot and no input');
    if (kind === 'animated' && shots.length < 3) report('an animated demo needs at least three shots');
    if (kind === 'interactive' && input.length === 0) report('an interactive demo needs input');
    for (const event of input) {
        const last = event.until ?? event.step;
        if (!Number.isInteger(event.step) || last < event.step) report('input without a valid step');
        if (!shots.some((shot) => shot >= last)) report(`no shot shows the input of step ${last}`);
    }
    if (!['copies', 'canvas'].includes(demo.enlarge)) report('enlarge has to be copies or canvas');
    if ((demo.enlarge === 'canvas') !== (demo.enlarge_reason !== undefined)) report('enlarge_reason goes with canvas');
    if (measure && !(measure.length === 2 && isRising(measure))) report('measure has to be [first, last]');
}

function checkCopies({ copies, light, copies_failed: failed = [], ...demo }, report) {
    if (copies !== undefined && !COPIES.includes(copies)) report(`copies has to be one of ${COPIES.join(', ')}`);
    if ((copies === undefined) !== (light === undefined)) {
        report('copies and light go together; run the command copies of benchmarks/run.mjs with --write');
    }
    for (const { copies: level, cell, reason } of failed) {
        if (!COPIES.includes(level) || demo[cell] !== 'run' || !PIXI_CELLS.includes(cell) || !reason) {
            report('copies_failed needs copies, a cell of PixiJS that runs, and a reason');
        }
        if (copies >= level) report(`copies is ${copies}, but ${cell} fails with ${level}`);
    }
}

/** Follows the imports from the main file of a demo. */
export async function sourceFiles(source) {
    const files = new Map();
    const packages = new Set();
    const visit = async (path) => {
        if (files.has(path)) return;
        const text = await readFile(join(REFERENCE, path), 'utf8');
        files.set(path, text);
        if (!/\.[tj]s$/.test(path)) return;
        for (const [, isType, name] of text.matchAll(/^import\s+(type\s)?[^;]*?['"]([^'"]+)['"];?/gm)) {
            if (isType) continue;
            if (!name.startsWith('.')) {
                packages.add(name);
                continue;
            }
            const base = posix.join(dirname(path), name);
            const found = ['', '.ts', '.js'].map((end) => base + end).find((file) => isFile(join(REFERENCE, file)));
            if (!found) throw new Error(`${path} imports ${name}, which does not exist`);
            await visit(found);
        }
    };
    await visit(source);
    return { files, packages };
}

function isFile(path) {
    return existsSync(path) && statSync(path).isFile();
}

async function checkFiles(demo, manifest, report) {
    const { files, packages } = await sourceFiles(demo.source);
    const isPatched = manifest.patch.some(({ file }) => files.has(file));
    if (isPatched !== (demo.patched === true)) report(`patched has to be ${isPatched}`);
    const wrong = WRONG_ON_WEBGPU.find(([, pattern]) => [...files.values()].some((text) => pattern.test(text)))?.[0];
    if (wrong !== demo.wrong_on_webgpu) report(`wrong_on_webgpu has to be ${wrong ?? 'left out'}`);
    const imported = [...packages].map((name) => name.split('/')[0]).filter((name) => name !== 'pixi.js');
    const expected = [...new Set(imported)].sort().join(' ');
    if ([...(demo.packages ?? [])].sort().join(' ') !== expected) report(`packages have to be: ${expected || 'none'}`);
    const isGraphics = [...files.values()].some((text) => text.includes('parseAsGraphicsContext'));
    const svgs = isGraphics ? [] : (demo.assets ?? []).filter((file) => file.endsWith('.svg'));
    if ((demo.rasterized?.join(' ') ?? 'left out') !== (svgs.join(' ') || 'left out')) report(`rasterized has to be: ${svgs.join(' ') || 'left out'}`);
    if (demo.rasterized && demo.r_n !== 'adapted') report('r_n has to be adapted, since resvg rasterizes the SVG files');
    if (demo.packages?.includes('gsap') !== (demo.gsap !== undefined)) report('gsap goes with the package gsap');
    for (const asset of demo.assets ?? []) {
        if (!isFile(join(REFERENCE, asset))) report(`${asset} does not exist`);
        if (!licenseOf(manifest, asset)) report(`${asset} is in no [[license]] table`);
    }
    const families = new Set(manifest.font.flatMap((font) => font.families));
    for (const family of demo.fonts ?? []) {
        if (!families.has(family)) report(`font ${family} is not in a [[font]] table`);
    }
}

/** The table that says under which license a file is. The longest path wins. */
export function licenseOf(manifest, asset) {
    return manifest.license
        .filter(({ path }) => asset === path || asset.startsWith(`${path}/`))
        .sort((a, b) => b.path.length - a.path.length)[0];
}

/** The demos and backends that PixiJS has to draw. */
export function pixiJobs(manifest, { demos = [], cells = PIXI_CELLS } = {}) {
    const unknown = demos.find((id) => !manifest.demo.some((demo) => demo.id === id));
    if (unknown) throw new Error(`there is no demo ${unknown}`);
    return manifest.demo
        .filter((demo) => demos.length === 0 || demos.includes(demo.id))
        .flatMap((demo) => cells.map((cell) => ({ demo, cell, backend: BACKENDS[cell] })))
        .filter(({ demo, cell }) => demo[cell] === 'run');
}
