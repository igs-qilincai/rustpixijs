#!/usr/bin/env node
// Entry point of the demo harness; see README.md.

import { existsSync } from 'node:fs';
import { readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { parseArgs } from 'node:util';

import { buildRpixi, desktopBuild, runDesktop } from './driver/build.mjs';
import { capture } from './driver/capture.mjs';
import { compare, textShare } from './driver/compare.mjs';
import { findCopies, recordCopies } from './driver/copies.mjs';
import { inspect, inspectPair } from './driver/inspect.mjs';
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
import { requireReference } from './driver/paths.mjs';
import { rpixiPageOf } from './driver/pages.mjs';
import { BACKEND_OF, directoryOf, judge, pixiBuild, rpixiBuild, store } from './driver/results.mjs';
import { RPIXI, serve } from './driver/server.mjs';

const USAGE = `usage: node tests/demos/run.mjs <command> [options]

  check      compare tests/demos.toml with the upstream directories
  pixi       draw the demos with PixiJS twice, and check that both runs give the same pictures
  patches    prove why the pictures of WebGPU need patches, or differ from those of WebGL
  copies     go down from --copies until PixiJS finishes a measurement on both backends
  build      build examples/demos for the browser into target/demos/rpixi/pkg
  rpixi      draw the demos with that build
  compare    compare the pictures of rpixi with those of PixiJS
  ports      build, draw and compare everything that is ported, or the named demos, on all three backends of rpixi
  view       show both sides next to each other, until Ctrl+C

options:
  --demo <id>        repeat to select several; the default is all of them
  --cell <cell>      pixi: p_gpu, p_gl; rpixi: r_gpu, r_gl; compare: r_gpu, r_gl, r_n; repeat to select several
  --copies <n>       1, 4, 16, 64 or 256. pixi: enlarge the demos, and only check that they run and repeat;
                     copies: where to start
  --write            copies: write the result to tests/demos.toml
  --release          build, compare, ports: with optimizations. compare: what the desktop was drawn with
  --workers <n>      browsers at the same time, default 4
  --port <n>         view: default is any free port

Pictures are written to target/demos. Exit codes: 0 everything passed, 1 something failed, 2 there is no verdict.`;

const NO_VERDICT = 2;
const CELL_OF = { webgpu: 'p_gpu', webgl2: 'p_gl' };
const CELLS = { pixi: PIXI_CELLS, rpixi: ['r_gpu', 'r_gl'], compare: RPIXI_CELLS };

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
    const counts = { passed: 0, shots: 0 };
    const waiting = Map.groupBy(jobs, ({ demo }) => demo);
    const drawn = new Map(jobs.map((job) => [job, []]));
    // An enlarged demo has to react to its input as before.
    const isTriedWithout = (job) => copies > 1 && job.demo.input.length > 0;
    const onResult = async ({ job, demo }, result) => {
        drawn.get(job).push({ ...result, isWithoutInput: demo !== job.demo });
        const own = waiting.get(job.demo);
        if (own.some((other) => drawn.get(other).length < (isTriedWithout(other) ? 3 : 2))) return;
        await finishDemo(manifest, own.map((other) => ({ ...other, results: drawn.get(other) })), { copies, counts });
        // All pictures together would take several gigabytes.
        for (const other of own) drawn.set(other, []);
    };
    const twice = jobs.flatMap((job) => [
        { ...job, job, nodes: true, alsoAsChrome: true },
        { ...job, job },
        ...(isTriedWithout(job) ? [{ ...job, job, demo: { ...job.demo, input: [] } }] : []),
    ]);
    const version = await capture(manifest, twice, { copies, workers, onResult });
    console.log(`\n${version}: ${counts.passed} of ${jobs.length} passed, ${counts.shots} pictures drawn twice`);
    return counts.passed < jobs.length ? 1 : 0;
}

/** Checks and stores the pictures that PixiJS has drawn of a demo, twice with each backend. */
async function finishDemo(manifest, cells, { copies, counts }) {
    const { demo } = cells[0];
    const build = await pixiBuild(manifest, demo);
    for (const cell of cells) {
        const withoutInput = cell.results.find(({ isWithoutInput }) => isWithoutInput);
        cell.results = cell.results.filter((found) => found !== withoutInput);
        cell.results.sort((a, b) => Number(!a.shots[0]?.nodes) - Number(!b.shots[0]?.nodes));
        const [result, repeated] = cell.results;
        cell.problems = copies === 1 ? await inspect(manifest, demo, result) : [...result.errors];
        cell.problems.push(...repeated.errors.map((error) => `second run: ${error}`));
        result.shots.forEach((shot, i) => {
            const other = repeated.shots[i];
            if (other && (shot.hash !== other.hash || shot.page?.hash !== other.page?.hash)) {
                cell.problems.push(`step ${shot.step}: the second run gives another picture`);
            }
        });
        // Where HTML shows what the input does, only the picture of the page changes.
        const looks = ({ shots }) => shots.map(({ hash, page }) => `${hash} ${page?.hash}`).join();
        if (withoutInput && looks(withoutInput) === looks(result)) cell.problems.push('the input changes nothing');
    }
    const [gpu, gl] = ['p_gpu', 'p_gl'].map((name) => cells.find(({ cell }) => cell === name));
    const isComplete = (cell) => cell?.results[0].errors.length === 0;
    if (copies === 1 && isComplete(gpu) && isComplete(gl)) {
        const pair = inspectPair(demo, gl.results[0].shots, gpu.results[0].shots);
        gl.problems.push(...pair.problems);
        gl.notes = pair.notes;
    }
    for (const { cell, results, problems, notes: found = [] } of cells) {
        const [result] = results;
        await store(directoryOf(cell, demo, { copies }), { ...result, errors: problems, build });
        counts.shots += result.shots.length;
        if (problems.length === 0) counts.passed++;
        const notes = [...found, ...[...new Set(result.warnings ?? [])].map((text) => `warning: ${text}`)];
        for (const { step, unmeasured, ...shot } of result.shots) {
            const look = (reason) => notes.push(`step ${step}, look at the picture: ${reason}`);
            if (unmeasured?.length > 0) look(`nothing changes without ${unmeasured.join(', ')}`);
            const share = textShare(shot);
            if (share >= 0.5) look(`texts cover ${Math.round(share * 100)} % of it`);
        }
        const lines = [...problems, ...notes].map((text) => `\n    ${text.replaceAll('\n', '\n    ')}`);
        console.log(`${problems.length > 0 ? 'FAIL' : 'ok  '} ${demo.id} ${cell}${lines.join('')}`);
    }
}

async function build(_, { release }) {
    const ids = await buildRpixi({ release });
    console.log(`${ids.length} demos are ported: ${ids.join(', ')}`);
    return 0;
}

/** Only draws what the build contains. The command `compare` reports the rest as not ported. */
async function rpixi(manifest, { demos, cells, workers }) {
    const list = join(RPIXI, 'ported.json');
    if (!existsSync(list)) throw new Error('there is no web build; run the command build first');
    const ported = JSON.parse(await readFile(list, 'utf8'));
    const jobs = manifest.demo
        .filter(({ id }) => ported.includes(id) && (demos.length === 0 || demos.includes(id)))
        .flatMap((demo) => cells.map((cell) => ({ demo, cell, backend: BACKEND_OF[cell] })))
        .filter(({ demo, cell }) => demo[cell] !== 'n/a');
    if (jobs.length === 0) throw new Error('the build contains none of these');
    let failed = 0;
    const build = await rpixiBuild();
    const onResult = async ({ demo, cell }, result) => {
        await store(directoryOf(cell, demo), { ...result, build });
        const { errors } = result;
        if (errors.length > 0) failed++;
        console.log([`${errors.length > 0 ? 'FAIL' : 'ok  '} ${demo.id} ${cell}`, ...errors].join('\n    '));
    };
    await capture(manifest, jobs, { workers, page: rpixiPageOf, onResult });
    return failed > 0 ? 1 : 0;
}

async function compareRpixi(manifest, { demos, cells, release }) {
    const counts = { passed: 0, failed: 0, 'not ported': 0, 'n/a': 0 };
    const rpixi = existsSync(RPIXI) ? await rpixiBuild() : undefined;
    const desktop = cells.includes('r_n') ? await desktopBuild({ release }) : undefined;
    for (const demo of manifest.demo.filter(({ id }) => demos.length === 0 || demos.includes(id))) {
        const builds = { pixi: await pixiBuild(manifest, demo), rpixi, desktop };
        for (const cell of cells) {
            if (demo[cell] === 'n/a') {
                counts['n/a']++;
                continue;
            }
            const { verdict, problems, notes } = await judge(demo, cell, { builds });
            counts[verdict]++;
            console.log([`${verdict.padEnd(10)} ${demo.id} ${cell}`, ...problems, ...notes].join('\n    '));
        }
    }
    console.log(`\n${Object.entries(counts).map(([name, count]) => `${count} ${name}`).join(', ')}`);
    return counts.failed + counts['not ported'] > 0 ? 1 : 0;
}

/** Everything after a change of the engine in one go, so that no picture of an older build is left. */
async function ports(manifest, { demos, release, workers }) {
    const ported = await buildRpixi({ release });
    const missing = demos.filter((id) => !ported.includes(id));
    if (missing.length > 0) throw new Error(`not ported: ${missing.join(', ')}`);
    const ids = demos.length > 0 ? demos : ported;
    const web = await rpixi(manifest, { demos: ids, cells: CELLS.rpixi, workers });
    const isOnDesktop = ({ id, r_n: state }) => ids.includes(id) && state !== 'n/a';
    const args = manifest.demo.filter(isOnDesktop).flatMap(({ id }) => ['--demo', id]);
    const { code: desktop } = args.length > 0 ? await runDesktop(args, { release }) : { code: 0 };
    return Math.max(web, desktop, await compareRpixi(manifest, { demos: ids, cells: RPIXI_CELLS, release }));
}

/**
 * Without its patch, a demo must fail on WebGPU with the known error. With it, the picture must be that of WebGL, which
 * draws the original. Where PixiJS draws something wrong on WebGPU, this must hold with corrections.js, and must not hold
 * without. Otherwise something else is wrong as well, or `wrong_on_webgpu` is out of date.
 */
async function patches(manifest, { demos, workers }) {
    const jobs = pixiJobs(manifest, { demos }).filter(({ demo }) => demo.patched || demo.wrong_on_webgpu);
    if (jobs.length === 0) throw new Error('PixiJS draws none of these wrong on WebGPU');
    const [onWebGpu, onWebGl] = ['webgpu', 'webgl2'].map((backend) => jobs.filter((job) => job.backend === backend));
    const drawWith = async (list, change) => {
        const { results } = await drawAll(manifest, list.map((job) => ({ ...job, ...change })), { workers });
        return (demo) => results.get(nameOf(list.find((job) => job.demo === demo)));
    };
    const originalOf = await drawWith(onWebGpu.filter(({ demo }) => demo.patched), { verbatim: true });
    const wrongOf = await drawWith(onWebGpu.filter(({ demo }) => demo.wrong_on_webgpu), { isUncorrected: true });
    const correctedOf = await drawWith(onWebGpu);
    const expectedOf = await drawWith(onWebGl, { nodes: true });

    let failed = 0;
    for (const { demo } of onWebGpu) {
        const problems = [...expectedOf(demo).errors];
        const expected = new Map(expectedOf(demo).shots.map((shot) => [shot.step, shot]));
        const differences = ({ errors, shots }) => {
            problems.push(...errors);
            return demo.shots.flatMap((step, i) => {
                if (expected.has(step) && shots[i]) return [{ step, ...compare(expected.get(step), shots[i]) }];
                problems.push(`step ${step}: there is no picture`);
                return [];
            });
        };
        if (demo.patched) {
            const errors = originalOf(demo).errors.join('\n');
            const { files } = await sourceFiles(demo.source);
            const { error } = manifest.patch.find(({ file }) => files.has(file));
            if (!errors.includes(error)) problems.push(`the original fails otherwise: ${errors || 'no error'}`);
        }
        const corrected = differences(correctedOf(demo));
        for (const { step, failures } of corrected) problems.push(...failures.map((text) => `step ${step}: ${text}`));
        const wrong = demo.wrong_on_webgpu ? differences(wrongOf(demo)) : [];
        if (demo.wrong_on_webgpu && wrong.every(({ failures }) => failures.length === 0)) {
            problems.push('wrong_on_webgpu is of no use: without the correction, the picture is that of WebGL too');
        }
        if (problems.length > 0) failed++;
        const facts = corrected.map(({ step, differing, allowed }, i) => {
            const before = wrong[i] ? `, ${wrong[i].differing} without the correction` : '';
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
            release: { type: 'boolean', default: false },
            workers: { type: 'string', default: '4' },
            port: { type: 'string', default: '0' },
        },
    });
    const commands = { check, pixi, patches, copies, build, rpixi, compare: compareRpixi, ports, view };
    if (!Object.hasOwn(commands, command ?? '')) throw new Error(USAGE);
    const known = CELLS[command] ?? PIXI_CELLS;
    const cells = values.cell ?? known;
    const unknown = cells.find((cell) => !known.includes(cell));
    if (unknown) throw new Error(`${command} knows no cell ${unknown}`);
    if (command === 'copies' && !values.copies) throw new Error('copies needs --copies, the number to start with');
    if (values.copies && !['pixi', 'copies'].includes(command)) throw new Error(`${command} draws no copies`);
    const [level, workers, port] = [values.copies ?? 1, values.workers, values.port].map(Number);
    if (!COPIES.includes(level)) throw new Error(`--copies has to be one of ${COPIES.join(', ')}`);
    if (!(Number.isInteger(workers) && workers > 0)) throw new Error('--workers needs a number');

    requireReference();
    const manifest = await readManifest();
    const missing = values.demo.find((id) => !manifest.demo.some((demo) => demo.id === id));
    if (missing) throw new Error(`there is no demo ${missing}`);
    const { demo: demos, write, release } = values;
    return commands[command](manifest, { demos, cells, copies: level, workers, port, write, release });
}

main().then(
    (code) => process.exit(code),
    (error) => {
        console.error(error.message);
        process.exit(NO_VERDICT);
    },
);
