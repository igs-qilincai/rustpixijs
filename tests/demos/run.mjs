#!/usr/bin/env node
// Entry point of the demo harness; see README.md.

import { mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { basename, dirname, join } from 'node:path';
import { parseArgs } from 'node:util';

import { capture } from './driver/capture.mjs';
import { compare, referenceOf } from './driver/compare.mjs';
import { findCopies, recordCopies } from './driver/copies.mjs';
import { toTrueType } from './driver/fonts.mjs';
import { inspect, picturesOf } from './driver/inspect.mjs';
import {
    COPIES,
    MANIFEST,
    PIXI_CELLS,
    RPIXI_CELLS,
    checkManifest,
    pixiJobs,
    readManifest,
    sourceFiles,
} from './driver/inventory.mjs';
import { OUTPUT, REFERENCE, requireReference } from './driver/paths.mjs';
import { rpixiPageOf } from './driver/pages.mjs';
import { decodePng, encodePng } from './driver/png.mjs';
import { RPIXI, serve } from './driver/server.mjs';

const USAGE = `usage: node tests/demos/run.mjs <command> [options]

  check      compare tests/demos.toml with the upstream directories
  pixi       draw the demos with PixiJS twice, and check that both runs give the same pictures
  patches    prove why the pictures of WebGPU need patches, or differ from those of WebGL
  copies     go down from --copies until PixiJS finishes a measurement on both backends
  rpixi      draw the demos with the web build of rpixi in target/demos/rpixi/pkg
  compare    compare the pictures of rpixi with those of PixiJS
  fonts      write TrueType versions of the WOFF fonts for rpixi
  view       show both sides next to each other, until Ctrl+C

options:
  --demo <id>        repeat to select several; the default is all of them
  --cell <cell>      pixi: p_gpu, p_gl; rpixi: r_gpu, r_gl; compare: r_gpu, r_gl, r_n; repeat to select several
  --copies <n>       1, 4, 16, 64 or 256. pixi: enlarge the demos, and only check that they run and repeat;
                     copies: where to start
  --write            copies: write the result to tests/demos.toml
  --workers <n>      browsers at the same time, default 4
  --port <n>         view: default is any free port

Pictures are written to target/demos. Exit codes: 0 everything passed, 1 something failed, 2 there is no verdict.`;

const NO_VERDICT = 2;
const CELL_OF = { webgpu: 'p_gpu', webgl2: 'p_gl' };
const WEB_CELLS = { r_gpu: 'webgpu', r_gl: 'webgl2' };
const CELLS = { pixi: PIXI_CELLS, rpixi: Object.keys(WEB_CELLS), compare: RPIXI_CELLS };

const nameOf = ({ demo, backend }) => `${demo.id} ${CELL_OF[backend]}`;

async function check(manifest) {
    const problems = await checkManifest(manifest);
    for (const problem of problems) console.error(problem);
    const { demo: demos } = manifest;
    const counts = [...PIXI_CELLS, ...RPIXI_CELLS].map((cell) => {
        const states = Object.groupBy(demos, (demo) => demo[cell]);
        return `${cell}: ${Object.entries(states)
            .map(([state, list]) => `${list.length} ${state}`)
            .join(', ')}`;
    });
    console.log([`${demos.length} demos`, ...counts].join('\n'));
    return problems.length > 0 ? 1 : 0;
}

/** Draws every job once. Resolves with the results by name. */
async function drawAll(manifest, jobs, options) {
    const results = new Map();
    const version = await capture(manifest, jobs, {
        ...options,
        onResult: (job, result) => results.set(nameOf(job), result),
    });
    return { results, version };
}

async function pixi(manifest, { demos, cells, copies, workers }) {
    const jobs = pixiJobs(manifest, { demos, cells });
    if (jobs.length === 0) throw new Error('PixiJS runs none of these');
    const first = await drawAll(manifest, jobs, { copies, workers });
    const second = await drawAll(manifest, jobs, { copies, workers });
    let failed = 0;
    let shots = 0;
    for (const job of jobs) {
        const [result, repeated] = [first, second].map(({ results }) => results.get(nameOf(job)));
        const problems = copies === 1 ? await inspect(manifest, job.demo, result) : [...result.errors];
        problems.push(...repeated.errors.map((error) => `second run: ${error}`));
        result.shots.forEach((shot, i) => {
            const other = repeated.shots[i];
            if (other && (shot.hash !== other.hash || shot.page?.hash !== other.page?.hash)) {
                problems.push(`step ${shot.step}: the second run gives another picture`);
            }
        });
        shots += result.shots.length;
        await store(directoryOf(CELL_OF[job.backend], job.demo, copies), result);
        if (problems.length > 0) failed++;
        const warnings = [...new Set(result.report?.warnings ?? [])].map((text) => `\n    warning: ${text}`);
        const lines = problems.map((text) => `\n    ${text.replaceAll('\n', '\n    ')}`);
        console.log(`${problems.length > 0 ? 'FAIL' : 'ok  '} ${nameOf(job)}${lines.join('')}${warnings.join('')}`);
    }
    console.log(`\n${first.version}: ${jobs.length - failed} of ${jobs.length} passed, ${shots} pictures drawn twice`);
    return failed > 0 ? 1 : 0;
}

function directoryOf(cell, demo, copies = 1) {
    const side = cell.startsWith('p') ? 'pixi' : 'rpixi';
    return join(OUTPUT, copies === 1 ? side : `${side}-${copies}`, cell, demo.id);
}

/** Writes `<step>.png`, with HTML also `<step>-page.png`, and `<step>.json` with the background and the texts. */
async function store(directory, { shots }) {
    await rm(directory, { recursive: true, force: true });
    await mkdir(directory, { recursive: true });
    for (const { step, background, texts, page, ...picture } of shots) {
        await writeFile(join(directory, `${step}.png`), encodePng(picture));
        await writeFile(join(directory, `${step}.json`), JSON.stringify({ background, texts }, null, 1));
        if (page) await writeFile(join(directory, `${step}-page.png`), encodePng(page));
    }
}

/** Only draws what the build contains. The command `compare` reports the rest as not ported. */
async function rpixi(manifest, { demos, cells, workers }) {
    const ported = JSON.parse(await readFile(join(RPIXI, 'ported.json'), 'utf8'));
    const jobs = manifest.demo
        .filter(({ id }) => ported.includes(id) && (demos.length === 0 || demos.includes(id)))
        .flatMap((demo) => cells.map((cell) => ({ demo, cell, backend: WEB_CELLS[cell] })))
        .filter(({ demo, cell }) => demo[cell] !== 'n/a');
    if (jobs.length === 0) throw new Error('the build contains none of these');
    let failed = 0;
    const onResult = async ({ demo, cell }, result) => {
        await store(directoryOf(cell, demo), result);
        const { errors } = result;
        if (errors.length > 0) failed++;
        console.log([`${errors.length > 0 ? 'FAIL' : 'ok  '} ${demo.id} ${cell}`, ...errors].join('\n    '));
    };
    await capture(manifest, jobs, { workers, page: rpixiPageOf, onResult });
    return failed > 0 ? 1 : 0;
}

async function readShot(cell, demo, step) {
    const base = join(directoryOf(cell, demo), String(step));
    const picture = async (path) => decodePng(await readFile(path));
    const shot = { ...(await picture(`${base}.png`)), ...JSON.parse(await readFile(`${base}.json`, 'utf8')) };
    if (demo.page && cell !== 'r_n') {
        shot.page = { ...(await picture(`${base}-page.png`)), background: shot.background, texts: [] };
    }
    return shot;
}

async function compareRpixi(manifest, { demos, cells }) {
    const counts = { passed: 0, failed: 0, 'not ported': 0, 'n/a': 0 };
    for (const demo of manifest.demo.filter(({ id }) => demos.length === 0 || demos.includes(id))) {
        for (const cell of cells) {
            if (demo[cell] === 'n/a') {
                counts['n/a']++;
                continue;
            }
            const problems = [];
            let isPorted = true;
            for (const step of demo.shots) {
                const reference = await readShot(referenceOf(demo, cell), demo, step).catch(() => {
                    throw new Error(`there are no pictures of PixiJS for ${demo.id}; run the command pixi first`);
                });
                const candidate = await readShot(cell, demo, step).catch((error) => {
                    if (error.code !== 'ENOENT') throw error;
                });
                if (!candidate) {
                    isPorted = false;
                    break;
                }
                for (const [name, picture] of picturesOf(demo, reference)) {
                    if (name === 'page' && cell === 'r_n') continue;
                    const { failures } = compare(picture, name === 'page' ? candidate.page : candidate);
                    problems.push(...failures.map((failure) => `step ${step}, ${name}: ${failure}`));
                }
            }
            const verdict = !isPorted ? 'not ported' : problems.length > 0 ? 'failed' : 'passed';
            counts[verdict]++;
            console.log([`${verdict.padEnd(10)} ${demo.id} ${cell}`, ...problems].join('\n    '));
        }
    }
    console.log(`\n${Object.entries(counts).map(([name, count]) => `${count} ${name}`).join(', ')}`);
    return counts.failed + counts['not ported'] > 0 ? 1 : 0;
}

/**
 * Without its patch, a demo must fail on WebGPU with the known error. With it, the picture must be that of WebGL, which
 * draws the original. Where the shadow is too narrow, this must hold once every pass of the blur has its own uniforms,
 * and must not hold without them. Otherwise something else is wrong as well, or `narrow_shadow` is out of date.
 */
async function patches(manifest, { demos, workers }) {
    const jobs = pixiJobs(manifest, { demos }).filter(({ demo }) => demo.patched || demo.narrow_shadow);
    if (jobs.length === 0) throw new Error('none of these has a patch or a narrow shadow');
    const [onWebGpu, onWebGl] = ['webgpu', 'webgl2'].map((backend) => jobs.filter((job) => job.backend === backend));
    const drawWith = async (list, change) => {
        const { results } = await drawAll(manifest, list.map((job) => ({ ...job, ...change })), { workers });
        return (demo) => results.get(nameOf(list.find((job) => job.demo === demo)));
    };
    const originalOf = await drawWith(onWebGpu.filter(({ demo }) => demo.patched), { verbatim: true });
    const narrowOf = await drawWith(onWebGpu.filter(({ demo }) => demo.narrow_shadow));
    const correctedOf = await drawWith(onWebGpu, { ownUniforms: true });
    const expectedOf = await drawWith(onWebGl);

    let failed = 0;
    for (const { demo } of onWebGpu) {
        const problems = [];
        const differences = (result) => {
            problems.push(...result.errors);
            return expectedOf(demo).shots.map((shot, i) => ({ step: shot.step, ...compare(shot, result.shots[i] ?? shot) }));
        };
        problems.push(...expectedOf(demo).errors);
        if (demo.patched) {
            const errors = originalOf(demo).errors.join('\n');
            const { files } = await sourceFiles(demo.source);
            const { error } = manifest.patch.find(({ file }) => files.has(file));
            if (!errors.includes(error)) problems.push(`the original fails otherwise: ${errors || 'no error'}`);
        }
        const corrected = differences(correctedOf(demo));
        for (const { step, failures } of corrected) problems.push(...failures.map((text) => `step ${step}: ${text}`));
        const narrow = demo.narrow_shadow ? differences(narrowOf(demo)) : [];
        if (demo.narrow_shadow && narrow.every(({ failures }) => failures.length === 0)) {
            problems.push('narrow_shadow is of no use: the picture is that of WebGL without own uniforms');
        }
        if (problems.length > 0) failed++;
        const facts = corrected.map(({ step, differing, allowed }, i) => {
            const before = narrow[i] ? `, ${narrow[i].differing} without own uniforms` : '';
            return `step ${step}: ${differing} pixels differ from WebGL, ${allowed} may${before}`;
        });
        console.log([`${problems.length > 0 ? 'FAIL' : 'ok  '} ${demo.id}`, ...facts, ...problems].join('\n    '));
    }
    console.log(`\n${onWebGpu.length - failed} of ${onWebGpu.length} demos passed`);
    return failed > 0 ? 1 : 0;
}

/** One demo after the other: others at the same time could use up what this one needs. */
async function copies(manifest, { demos, copies: start, write }) {
    let failed = 0;
    for (const demo of manifest.demo.filter(({ id }) => demos.length === 0 || demos.includes(id))) {
        const found = await findCopies(manifest, demo, start);
        if (!found.copies) failed++;
        const reasons = found.failed.map((entry) => `${entry.copies}, ${entry.cell}: ${entry.reason}`);
        console.log([`${demo.id}: ${found.copies ?? 'not even one works'}`, ...reasons].join('\n    '));
        if (!write || !found.copies) continue;
        const above = (demo.copies_failed ?? []).filter((entry) => entry.copies > start);
        const text = await readFile(MANIFEST, 'utf8');
        await writeFile(MANIFEST, recordCopies(text, demo.id, { ...found, failed: [...found.failed, ...above] }));
    }
    return failed > 0 ? 1 : 0;
}

async function fonts(manifest) {
    const files = new Set(manifest.demo.flatMap(({ assets }) => assets).filter((file) => /\.woff2?$/.test(file)));
    for (const file of files) {
        const target = join(OUTPUT, 'fonts', `${basename(file).replace(/\.woff2?$/, '')}.ttf`);
        await mkdir(dirname(target), { recursive: true });
        await writeFile(target, toTrueType(await readFile(join(REFERENCE, file))));
        console.log(target);
    }
    return 0;
}

async function view(manifest, { port }) {
    const { url } = await serve(manifest, { port });
    console.log(`${url}/\nStop with Ctrl+C.`);
    return new Promise(() => {});
}

async function main() {
    const [command, ...rest] = process.argv.slice(2);
    const { values } = parseArgs({
        args: rest,
        options: {
            demo: { type: 'string', multiple: true, default: [] },
            cell: { type: 'string', multiple: true },
            copies: { type: 'string' },
            write: { type: 'boolean', default: false },
            workers: { type: 'string', default: '4' },
            port: { type: 'string', default: '0' },
        },
    });
    const commands = { check, pixi, patches, copies, rpixi, compare: compareRpixi, fonts, view };
    if (!Object.hasOwn(commands, command ?? '')) throw new Error(USAGE);
    const known = CELLS[command] ?? PIXI_CELLS;
    const cells = values.cell ?? known;
    const unknown = cells.find((cell) => !known.includes(cell));
    if (unknown) throw new Error(`${command} knows no cell ${unknown}`);
    if (command === 'copies' && !values.copies) throw new Error('copies needs --copies, the number to start with');
    const [level, workers, port] = [values.copies ?? 1, values.workers, values.port].map(Number);
    if (!COPIES.includes(level)) throw new Error(`--copies has to be one of ${COPIES.join(', ')}`);
    if (!(Number.isInteger(workers) && workers > 0)) throw new Error('--workers needs a number');

    requireReference();
    const manifest = await readManifest();
    const missing = values.demo.find((id) => !manifest.demo.some((demo) => demo.id === id));
    if (missing) throw new Error(`there is no demo ${missing}`);
    return commands[command](manifest, { demos: values.demo, cells, copies: level, workers, port, write: values.write });
}

main().then(
    (code) => process.exit(code),
    (error) => {
        console.error(error.message);
        process.exit(NO_VERDICT);
    },
);
