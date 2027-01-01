// Compares rpixi-spine with the official runtime for PixiJS: both draw every animation of the official example projects at
// several times, and the pictures and the geometry behind them have to match. README.md describes the rules.
//
// usage: node crates/rpixi-spine/compare/run.mjs [options] [part of the name of a skeleton]...
//
//   --cells <r_n,r_gpu,r_gl>   what to draw with: Metal, Vulkan or Direct3D, WebGPU, and WebGL2. All by default
//   --workers <count>          how many skeletons are drawn at the same time, 3 by default
//   --keep                     writes all pictures, not only those that fail
//   --include-disputed         also compare animations where the two official runtimes disagree
//
// Needs the files of fetch.mjs, the PixiJS package, and the examples as described in EVALUATION.md. Pictures go to
// target/spine. None of them may be committed. Exit codes: 0 everything matches, 1 something does not, 2 there is no
// verdict.

import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { existsSync } from 'node:fs';
import { mkdir, readdir, rm, writeFile } from 'node:fs/promises';
import { basename, join } from 'node:path';
import { parseArgs } from 'node:util';

import { compare } from '../../../tests/demos/driver/compare.mjs';
import { encodePng } from '../../../tests/demos/driver/png.mjs';
import { Chrome } from '../../../tests/visual/driver/chrome.mjs';
import { serve } from '../../../tests/visual/driver/server.mjs';
import {
    ROOT, UPSTREAM, findWasmBindgen, runOrThrow, targetDirectory,
} from '../../../tests/visual/driver/tools.mjs';
import { compareGeometry, comparePose } from './geometry.mjs';
import { unpackShots } from './shots.mjs';
import { runWorkers, workerCount } from './workers.mjs';

const HERE = import.meta.dirname;
const EXAMPLES = process.env.SPINE_EXAMPLES_DIR ?? join(UPSTREAM, '../spine-examples/examples');
const NPM = join(UPSTREAM, '../npm');
const OUTPUT = join(ROOT, 'target/spine');
const WEB = join(OUTPUT, 'web');

const SIZE = 512;
const MARGIN = 16;
/** Neither black nor white nor gray, so that every blend mode shows. */
const BACKGROUND = [90, 120, 150];
/** In seconds. Exact in both number types, and no keys of the examples lie on a multiple of it, see EVALUATION.md. */
const STEP = 65 / 4096;
/** Shares of an animation after which it is drawn. The last one is in the second round. */
const TIMES = [0, 0.25, 0.5, 0.75, 1.1];
const TIMEOUT = 300_000;
/** Where the official runtimes disagree with each other, so that there is nothing to compare with. */
const DISPUTED = [
    {
        skeleton: 'diamond-pro',
        animation: 'rotation',
        reason: 'the time of a slider is at the end of its animation or at its start, depending on how numbers are rounded',
    },
];
const PAGES = {
    p_gl: 'official.html?backend=webgl',
    p_gpu: 'official.html?backend=webgpu',
    r_gl: 'rpixi.html?backend=webgl',
    r_gpu: 'rpixi.html?backend=webgpu',
};

/** All skeletons, each with both of its atlases. */
async function findSkeletons(wanted) {
    const found = [];
    for (const project of (await readdir(EXAMPLES)).sort()) {
        const directory = join(EXAMPLES, project, 'export');
        if (!existsSync(directory)) continue;
        const files = (await readdir(directory)).sort();
        const atlases = files.filter((file) => file === `${project}.atlas` || file === `${project}-pma.atlas`);
        for (const file of files.filter((file) => file.endsWith('.skel'))) {
            for (const atlas of atlases) {
                const name = `${basename(file, '.skel')} (${atlas})`;
                if (wanted.length > 0 && !wanted.some((part) => name.includes(part))) continue;
                const [skeleton, pages] = [file, atlas].map((file) => `${project}/export/${file}`);
                found.push({ name, files: { skeleton, atlas: pages } });
            }
            if (atlases.length === 0) console.log(`skip ${file}: the examples have no atlas for it`);
        }
    }
    return found;
}

/** Every animation once. Skeletons with skins wear another one in each. */
function runsOf({ animations, skins, slots }, hasObjects) {
    const occupied = hasObjects && slots > 0 ? [0.2, 0.5, 0.8].map((share) => Math.floor(slots * share)) : [];
    const wearable = skins.filter((name) => name !== 'default');
    return animations.map(({ name, duration }, index) => {
        const steps = Math.ceil(duration / STEP);
        const shots = new Set(TIMES.map((share) => Math.round(steps * share)));
        // Physics may move a skeleton without an animation.
        if (steps === 0) shots.add(30);
        return {
            animation: name,
            skins: wearable.length > 0 ? [wearable[index % wearable.length]] : [],
            shots: [...shots],
            slots: [...new Set(occupied)],
        };
    });
}

/** Squares in some of the slots. */
function objectsOf({ slots }, [scale], clipped) {
    if (slots.length === 0) return [];
    return [...new Set([...clipped, ...slots])].map((slot, i) => ({
        slot, size: 40 / scale, color: [255, 64, 160], follow: i % 2 === 1, tint: i % 2 === 0,
    }));
}

/** Scale and position with which a box fills the picture. */
function fit([left, top, right, bottom]) {
    const scale = Math.min((SIZE - 2 * MARGIN) / Math.max(right - left, bottom - top, 1), 2);
    return [scale, SIZE / 2 - ((left + right) / 2) * scale, SIZE / 2 - ((top + bottom) / 2) * scale];
}

async function buildWeb() {
    const target = ['--target', 'wasm32-unknown-unknown'];
    await runOrThrow('cargo', [...CARGO, ...target]);
    const wasm = join(await targetDirectory(), target[1], 'release/examples/compare.wasm');
    await runOrThrow(findWasmBindgen('wasm-bindgen'), [
        wasm, '--target', 'web', '--no-typescript', '--out-dir', WEB,
    ]);
}

const CARGO = ['build', '--quiet', '--release', '--locked', '-p', 'rpixi-spine', '--example', 'compare'];

async function buildDesktop() {
    await runOrThrow('cargo', CARGO);
    return join(await targetDirectory(), 'release/examples/compare');
}

/** examples/compare.rs on the desktop. */
class Desktop {
    #child;
    #output;
    #exited;

    constructor(program) {
        this.#child = spawn(program, [EXAMPLES], { stdio: ['pipe', 'pipe', 'inherit'] });
        this.started = once(this.#child, 'spawn');
        this.#exited = new Promise((resolve) => this.#child.once('close', resolve));
        this.#output = this.#child.stdout[Symbol.asyncIterator]();
        this.#child.stdin.on('error', () => {}); // The end of the output tells.
    }

    async draw(job) {
        this.#child.stdin.write(`${JSON.stringify(job)}\n`);
        const runs = [];
        for (let i = 0; i < job.runs.length; i++) {
            const length = (await this.#read(4)).readUInt32LE();
            runs.push(await this.#read(length));
        }
        return runs;
    }

    #rest = Buffer.alloc(0);

    async #read(length) {
        const parts = [this.#rest];
        let size = this.#rest.length;
        while (size < length) {
            const { value, done } = await this.#output.next();
            if (done) throw new Error('the program for the desktop has ended');
            parts.push(value);
            size += value.length;
        }
        const all = Buffer.concat(parts);
        this.#rest = all.subarray(length);
        return all.subarray(0, length);
    }

    async close() {
        this.#child.stdin.end();
        // The browser can fail while the desktop is still writing pictures.
        this.#child.stdout.resume();
        const timer = setTimeout(() => this.#child.kill('SIGKILL'), 5000);
        await this.#exited;
        clearTimeout(timer);
    }
}

/** A browser with a page for each cell, and a program for the desktop. */
class Worker {
    #uploads = new Map();
    #pages = {};

    constructor(cells, program) {
        this.cells = cells;
        this.program = program;
    }

    async open() {
        const mounts = { '/compare/': HERE, '/npm/': NPM, '/web/': WEB, '/examples/': EXAMPLES };
        this.server = await serve(mounts, '/hidden/', (path, body) => this.#uploads.set(path, body));
        this.chrome = await Chrome.launch();
        for (const cell of ['p_gl', 'p_gpu', ...this.cells].filter((cell) => PAGES[cell])) {
            const page = await this.chrome.newPage();
            await page.open(`${this.server.url}/compare/${PAGES[cell]}`);
            await page.evaluate(`(${waitUntilReady})()`);
            this.#pages[cell] = page;
        }
        if (this.cells.includes('r_n')) {
            this.desktop = new Desktop(this.program);
            await this.desktop.started;
        }
    }

    /** Lets PixiJS say what there is to draw, and where. */
    async plan(files) {
        const page = this.#pages.p_gl;
        const call = (name, job) => page.evaluate(`${name}(${JSON.stringify(job)})`, { timeout: TIMEOUT });
        // One of the two atlases is enough for them.
        const runs = runsOf(await call('describe', files), !files.atlas.endsWith('-pma.atlas'));
        const boxes = await call('measure', { ...files, step: STEP, runs });
        const placed = runs.map((run, i) => {
            const { box, clipped } = boxes[i];
            const transform = fit(box);
            return { ...run, transform, objects: objectsOf(run, transform, clipped) };
        });
        return { ...files, size: SIZE, background: BACKGROUND, step: STEP, runs: placed };
    }

    /** The shots of all runs by cell. */
    async draw(job) {
        const results = {};
        const inPage = async ([cell, page]) => {
            const upload = `/${cell}`;
            await page.evaluate(`draw(${JSON.stringify(job)}, '${upload}')`, { timeout: TIMEOUT });
            results[cell] = job.runs.map((_, i) => unpackShots(this.#uploads.get(`${upload}/${i}`)));
            if (page.errors.length > 0) throw new Error(`${cell}: ${page.errors.join('\n')}`);
        };
        const onDesktop = async () => {
            if (this.desktop) results.r_n = (await this.desktop.draw(job)).map(unpackShots);
        };
        await Promise.all([...Object.entries(this.#pages).map(inPage), onDesktop()]);
        this.#uploads.clear();
        return results;
    }

    async close() {
        await Promise.all([this.desktop?.close(), this.chrome?.close(), this.server?.close()]);
    }
}

/** Runs in the page. */
async function waitUntilReady() {
    while (!globalThis.isReady) await new Promise((resolve) => setTimeout(resolve, 5));
}

/** What `compare` needs besides the picture. There are no texts. */
function pictureOf({ width, height, pixels }) {
    return { width, height, pixels, plain: pixels, texts: [], background: [...BACKGROUND, 255] };
}

function original(shot) {
    return shot.maskTrace ? { ...shot, pixels: shot.firstPixels } : shot;
}

function comparePixels(cell, shot, gl, gpu) {
    const references = cell === 'r_gl' ? [gl, gpu] : [gpu];
    const result = compare(references[0], pictureOf(shot), references[1]);
    // There are no texts, so that it says everything twice.
    result.failures = result.failures.filter((text) => {
        return !text.startsWith('without texts') && !(text.includes('only one color') && hasOneColor(gpu));
    });
    return result;
}

/** Portals, for example, hide everything at first. */
function hasOneColor({ pixels: { buffer } }) {
    const colors = new Uint32Array(buffer);
    return colors.every((color) => color === colors[0]);
}

/** Compares the shots of a job, and returns what there is to say about each cell. */
async function judge(name, job, results, cells, { keep, includeDisputed }) {
    const summary = {
        shots: 0, slots: 0, bones: 0, empty: 0, still: 0, disputed: 0, failures: [], worst: {}, geometry: 0, pose: 0,
        redraws: 0, firstChecks: 0, firstFailures: 0,
    };
    for (const [i, run] of job.runs.entries()) {
        const disputed = DISPUTED.find(({ skeleton, animation }) => {
            return name.startsWith(`${skeleton} `) && animation === run.animation;
        });
        if (disputed && !includeDisputed) {
            summary.disputed += run.shots.length;
            console.log(`skip ${run.animation} of ${name}: ${disputed.reason}`);
            continue;
        }
        for (const [j, number] of run.shots.entries()) {
            const [p_gl, p_gpu] = ['p_gl', 'p_gpu'].map((cell) => results[cell][i][j]);
            const [gl, gpu] = [p_gl, p_gpu].map(pictureOf);
            const what = `${run.animation}${run.skins.length > 0 ? ` with ${run.skins}` : ''}, update ${number}`;
            const directory = join(OUTPUT, 'pictures', name, `${run.animation}-${number}`.replaceAll('/', '_'));
            const traces = {};
            const initial = {};
            for (const [cell, shot] of [['p_gl', p_gl], ['p_gpu', p_gpu]]) {
                if (!shot.maskTrace) continue;
                if (number !== 0 || !shot.firstPixels) throw new Error('unexpected first-draw trace');
                summary.redraws++;
                traces[cell] = shot.maskTrace;
                await mkdir(directory, { recursive: true });
                await writeFile(join(directory, `${cell}-first.png`), encodePng(original(shot)));
            }
            const wasRedrawn = Object.keys(traces).length > 0;
            summary.shots++;
            summary.slots += p_gpu.slots.length;
            summary.bones += p_gpu.bones.length;
            const isEmpty = hasOneColor(p_gpu);
            summary.empty += isEmpty;
            const before = results.p_gpu[i][j - 1];
            if (before && compare(gpu, pictureOf(before)).failures.length === 0) summary.still++;
            for (const cell of cells) {
                const shot = results[cell][i][j];
                if (p_gpu.maskTrace || (cell === 'r_gl' && p_gl.maskTrace)) {
                    const raw = comparePixels(cell, shot, pictureOf(original(p_gl)), pictureOf(original(p_gpu)));
                    initial[cell] = raw;
                    summary.firstChecks++;
                    summary.firstFailures += Number(raw.failures.length !== 0);
                }
                const { failures: problems, differing, allowed } = comparePixels(cell, shot, gl, gpu);
                summary.worst[cell] = Math.max(summary.worst[cell] ?? 0, differing / allowed);
                const pose = comparePose(p_gpu, shot);
                const geometry = compareGeometry(p_gpu, shot);
                summary.pose = Math.max(summary.pose, pose.distance);
                summary.geometry = Math.max(summary.geometry, geometry.distance * run.transform[0]);
                problems.push(...pose.failures, ...geometry.failures);
                if (problems.length > 0) summary.failures.push({ what: `${cell} ${what}`, problems });
                if (problems.length === 0 && !keep && !wasRedrawn) continue;
                await mkdir(directory, { recursive: true });
                for (const [cell_, picture] of [['p_gl', p_gl], ['p_gpu', p_gpu], [cell, shot]]) {
                    await writeFile(join(directory, `${cell_}.png`), encodePng(picture));
                }
            }
            if (wasRedrawn) {
                const detail = Object.entries(initial).map(([cell, raw]) => `${cell} ${raw.differing}/${raw.allowed}`);
                console.log(`mask redraw ${name} ${what} (${Object.keys(traces)}), first differing/allowed: ${detail.join(', ')}`);
                await writeFile(join(directory, 'mask-trace.json'), JSON.stringify({ traces, initial }, null, 2));
            }
        }
    }
    return summary;
}

async function main() {
    const { values, positionals } = parseArgs({
        allowPositionals: true,
        options: {
            cells: { type: 'string', default: 'r_n,r_gpu,r_gl' },
            workers: { type: 'string', default: '3' },
            keep: { type: 'boolean', default: false },
            'include-disputed': { type: 'boolean', default: false },
        },
    });
    const cells = values.cells.split(',');
    const count = workerCount(values.workers);
    if (cells.some((cell) => !['r_n', 'r_gpu', 'r_gl'].includes(cell))) throw new Error('unknown cell');
    for (const path of [EXAMPLES, join(NPM, 'pixi.js'), join(NPM, '@esotericsoftware/spine-pixi-v8')]) {
        if (!existsSync(path)) throw new Error(`${path} is missing, see the comments in run.mjs`);
    }
    const queue = await findSkeletons(positionals);
    if (queue.length === 0) throw new Error('there is no such skeleton');
    await rm(OUTPUT, { recursive: true, force: true });
    const program = cells.includes('r_n') ? await buildDesktop() : undefined;
    if (cells.some((cell) => PAGES[cell])) await buildWeb();

    const start = performance.now();
    const all = await runWorkers(queue, count, () => new Worker(cells, program), async (worker, next) => {
        const job = await worker.plan(next.files);
        const results = await worker.draw(job);
        const summary = await judge(next.name, job, results, cells, {
            keep: values.keep, includeDisputed: values['include-disputed'],
        });
        const { shots, failures, worst, geometry } = summary;
        const shares = cells.map((cell) => `${cell} ${((worst[cell] ?? 0) * 100).toFixed(1)} %`).join(', ');
        const verdict = failures.length > 0 ? 'FAIL' : 'ok  ';
        console.log(
            `${verdict} ${next.name}: ${job.runs.length} animations, ${shots} shots, ` +
                `of what may differ: ${shares}, vertices: ${geometry.toFixed(3)} px, bone error: ${summary.pose.toFixed(5)}`,
        );
        for (const { what, problems } of failures.slice(0, 10)) {
            console.log(`     ${what}: ${problems.join('; ')}`);
        }
        if (failures.length > 10) console.log(`     and ${failures.length - 10} more`);
        return summary;
    });
    const sum = (key) => all.reduce((sum, summary) => sum + summary[key], 0);
    const failures = all.reduce((count, summary) => count + summary.failures.length, 0);
    console.log(
        `${all.length} skeletons with one atlas each, ${sum('shots')} shots of ${sum('bones')} bones and ${sum('slots')} slots, ` +
            `${sum('empty')} without anything to see, ` +
            `${sum('redraws')} official mask redraws (${sum('firstFailures')}/${sum('firstChecks')} initial comparisons failed), ` +
            `${sum('still')} like the one before, ${sum('disputed')} disputed, ${failures} failures in ${Math.round((performance.now() - start) / 1000)} s`,
    );
    return failures === 0;
}

try {
    process.exitCode = (await main()) ? 0 : 1;
} catch (error) {
    console.error(error.message);
    process.exitCode = 2;
}
