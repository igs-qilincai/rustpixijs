#!/usr/bin/env node
// Entry point of the visual harness; see README.md.

import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { parseArgs } from 'node:util';

import { captureInChrome, serveScenes } from './driver/scenes.mjs';
import { HARNESS, ROOT, findWasmBindgen, run, runOrThrow } from './driver/tools.mjs';

const USAGE = `usage: node tests/visual/run.mjs <command> [options]

  scenes --milestone <M0..M9>   draw and judge the scenes of a milestone
  test [cargo test arguments]   run Rust tests in Chrome, for example: test -p rpixi --test events
  selftest                      prove that the harness catches wrong pictures on every backend
  check                         compare the acceptance lists with the upstream checkout
  bless --milestone <M> --scene <id> [--replace]
                                store the Metal picture of a scene as its own reference

options of scenes:
  --backend <metal|webgpu|webgl2>   repeat to select several; the default is all three
  --scene <id>                      repeat to select several
  --out <directory>                 default: target/visual/<milestone>
  --release                         build with optimizations
  --timeout <seconds>               per scene in the browser, default 30

Exit codes: 0 everything passed, 1 something failed, 2 there is no verdict.`;

const BACKENDS = ['metal', 'webgpu', 'webgl2'];
const NO_VERDICT = 2;
/** `visual capture` stopped at a scene that never finished. */
const INTERRUPTED = 3;

async function buildNative(release) {
    const profile = release ? ['--release'] : [];
    await runOrThrow('cargo', ['build', '--quiet', '-p', 'rpixi-visual', '--bin', 'visual', ...profile]);
    return join(await targetDirectory(), release ? 'release' : 'debug', 'visual');
}

async function buildWeb(release, directory) {
    const profile = release ? ['--release'] : [];
    const target = 'wasm32-unknown-unknown';
    const args = ['build', '--quiet', '-p', 'rpixi-visual', '--bin', 'visual', '--target', target];
    await runOrThrow('cargo', [...args, ...profile]);
    const wasm = join(await targetDirectory(), target, release ? 'release' : 'debug', 'visual.wasm');
    const options = ['--target', 'web', '--no-typescript', '--out-dir', directory];
    await runOrThrow(findWasmBindgen('wasm-bindgen'), [wasm, ...options]);
}

async function targetDirectory() {
    const args = ['metadata', '--no-deps', '--format-version', '1'];
    return JSON.parse(await runOrThrow('cargo', args, { capture: true })).target_directory;
}

const repeat = (name, values) => values.flatMap((value) => [name, value]);

/** Draws the scenes on the selected backends and judges them. Resolves with the exit code. */
async function runScenes(options) {
    const { suite, backends, scenes = [], out, fault, timeout, release, builds, quiet } = options;
    const native = builds?.native ?? (await buildNative(release));
    const selection = ['--suite', suite, '--out', out, ...repeat('--scene', scenes)];
    await runOrThrow(native, ['clear', ...selection]);
    const faults = fault ? ['--fault', fault] : [];

    if (backends.includes('metal')) {
        await captureNative(native, [...selection, ...faults, '--timeout', `${timeout / 1000}`]);
    }
    const listing = await runOrThrow(native, ['jobs', ...selection], { capture: true });
    const jobs = Object.fromEntries(
        Object.entries(JSON.parse(listing)).filter(
            ([name, list]) => name !== 'metal' && backends.includes(name) && list.length > 0,
        ),
    );
    if (Object.keys(jobs).length > 0) {
        const pkg = builds?.pkg ?? join(out, 'pkg');
        if (!builds) await buildWeb(release, pkg);
        const version = await captureInChrome({ suite, jobs, pkg, out, fault, timeout });
        console.log(`Browser: ${version}`);
    }
    const arguments_ = ['judge', ...selection, ...repeat('--backend', backends)];
    const { code, output } = await run(native, arguments_, { capture: true });
    const report = code === NO_VERDICT ? '' : `\nReport: ${join(out, 'report')}`;
    console.log(quiet ? output.split('\n')[0] : `${output}${report}`);
    return code;
}

async function captureNative(native, options) {
    let code = INTERRUPTED;
    for (let resume = []; code === INTERRUPTED; resume = ['--continue']) {
        ({ code } = await run(native, ['capture', ...options, ...resume]));
    }
    if (code !== 0) throw new Error(`visual capture failed with exit code ${code}`);
}

const IS_DIFFERENT = /pixels differ|pixels are off/;

/** The defects each suite can show, and what the report has to say about them. */
const FAULTS = {
    // The test double.
    selftest: {
        blank: /single color|control picture/,
        shift: IS_DIFFERENT,
        recolor: IS_DIFFERENT,
        resize: /^size is/,
        error: /injected error/,
        panic: /injected panic/,
        hang: /no result after/,
        spin: /no result after/,
        fallback: /was drawn with/,
    },
    // rpixi itself.
    M0: {
        'missing-sprite': IS_DIFFERENT,
        'wrong-texture': IS_DIFFERENT,
        'moved-sprite': IS_DIFFERENT,
        'wrong-tint': IS_DIFFERENT,
        fallback: /was drawn with/,
    },
};

function isAffected(suite, fault, { id, backend }) {
    // An empty picture stays empty when it is moved. Recoloring the whole output is visible.
    if (fault === 'shift') return id !== 'double-hidden';
    // It has a single texture.
    if (fault === 'wrong-texture') return id !== 'm0-pixel-centers';
    // On the desktop there is no other backend to fall back to.
    if (fault === 'fallback') return suite === 'selftest' || backend !== 'metal';
    return true;
}

/**
 * Runs the scenes of the test double and those of M0, first untouched and then with every defect they can
 * show. Each defect must fail every scene it affects, on every backend, and must be reported for what
 * it is.
 */
async function selftest({ timeout }) {
    const directory = await mkdtemp(join(tmpdir(), 'rpixi-selftest-'));
    const problems = [];
    try {
        const pkg = join(directory, 'pkg');
        const builds = { native: await buildNative(false), pkg };
        await buildWeb(false, pkg);
        const attempt = async (suite, name, options = {}) => {
            console.log(`\n==> self-test: ${suite}, ${name}`);
            const out = join(directory, `${suite}-${name}`);
            const code = await runScenes({
                suite,
                backends: BACKENDS,
                out,
                timeout,
                builds,
                quiet: true,
                ...options,
            });
            const report = await readFile(join(out, 'report/summary.json'), 'utf8').catch(() => null);
            return { code, rows: report ? JSON.parse(report).rows : [] };
        };

        for (const [suite, faults] of Object.entries(FAULTS)) {
            const healthy = await attempt(suite, 'healthy');
            const drawn = new Set(healthy.rows.map((row) => row.id)).size;
            if (healthy.code !== 0 || drawn === 0 || healthy.rows.length !== drawn * BACKENDS.length) {
                problems.push(`${suite}: expected every scene to pass on every backend`);
            }
            for (const [fault, reason] of Object.entries(faults)) {
                const options = { fault };
                if (fault === 'hang' || fault === 'spin') options.timeout = 1000;
                const { code, rows } = await attempt(suite, fault, options);
                if (code !== 1) problems.push(`${fault}: exit code is ${code}, expected 1`);
                if (rows.length === 0) problems.push(`${fault}: there is no report`);
                for (const row of rows) {
                    const isNoticed = row.failures.some((failure) => reason.test(failure));
                    if (isNoticed !== isAffected(suite, fault, row)) {
                        const found = row.failures.join('; ') || 'passed';
                        problems.push(`${fault}: ${row.id} on ${row.backend}: ${found}`);
                    }
                }
            }
        }

        const unknown = await attempt('selftest', 'unknown-scene', { scenes: ['no-such-scene'] });
        if (unknown.code !== NO_VERDICT) problems.push('unknown-scene: expected no verdict');

        console.log('\n==> self-test: reference pictures stay hidden');
        const server = await serveScenes(pkg);
        const folder = 'reference/tests/visual';
        for (const [path, status] of [
            [`${folder}/assets/bunny.png`, 200],
            [`${folder}/snapshots/sprite-scene-ts-webgpu.png`, 404],
            [`${folder}/assets/%2e%2e%2fSnapshots/sprite-scene-ts-webgpu.png`, 404],
            [`${folder}%5csnapshots%5csprite-scene-ts-webgpu.png`, 404],
        ]) {
            const response = await fetch(`${server.url}/${path}`);
            if (response.status !== status) problems.push(`${path}: status ${response.status}`);
        }
        await server.close();

        console.log('\n==> self-test: Rust tests in Chrome');
        const tests = ['-p', 'rpixi-visual', '--test', 'web'];
        const working = await testInChrome([...tests, '--test', 'both']);
        if (working.code !== 0) problems.push('the Rust tests in Chrome failed');
        const broken = await testInChrome([...tests, '--', '--include-ignored', 'broken'], {
            capture: true,
        });
        const noticed = broken.output.match(/^test broken_\w+ \.\.\. FAIL$/gm)?.length;
        if (broken.code === 0 || noticed !== 2) problems.push('broken Rust tests were not noticed');
        else console.log('Both broken tests were noticed.');
        const none = await testInChrome([...tests, 'no_such_test'], { capture: true });
        if (none.code !== NO_VERDICT) problems.push('a run without any test was not noticed');
    } finally {
        await rm(directory, { recursive: true, force: true });
    }
    if (problems.length > 0) {
        console.error(`\nSelf-test failed:\n${problems.join('\n')}`);
        return 1;
    }
    console.log('\nSelf-test passed.');
    return 0;
}

async function testInChrome(args, options) {
    const directory = await mkdtemp(join(tmpdir(), 'rpixi-tests-'));
    const tally = join(directory, 'passed');
    try {
        const result = await cargoTest(args, { ...options, env: { RPIXI_TEST_TALLY: tally } });
        const passed = await readFile(tally, 'utf8').catch(() => '');
        if (result.code !== 0 || passed.split('\n').some((count) => Number(count) > 0)) return result;
        console.error('No test ran, so there is no verdict.');
        return { ...result, code: NO_VERDICT };
    } finally {
        await rm(directory, { recursive: true, force: true });
    }
}

function cargoTest(args, options) {
    const target = 'wasm32-unknown-unknown';
    const runner = [process.execPath, join(HARNESS, 'driver/wasm-test-runner.mjs')];
    const config = `target.${target}.runner=${JSON.stringify(runner)}`;
    return run('cargo', ['--config', config, 'test', '--target', target, ...args], options);
}

async function main() {
    const [command, ...rest] = process.argv.slice(2);
    if (command === 'test') return (await testInChrome(rest)).code;
    const { values } = parseArgs({
        args: rest,
        options: {
            milestone: { type: 'string' },
            backend: { type: 'string', multiple: true, default: BACKENDS },
            scene: { type: 'string', multiple: true, default: [] },
            out: { type: 'string' },
            release: { type: 'boolean', default: false },
            replace: { type: 'boolean', default: false },
            timeout: { type: 'string', default: '30' },
        },
    });
    const timeout = Number(values.timeout) * 1000;
    if (!(timeout > 0)) throw new Error('--timeout needs a number of seconds');
    const unknown = values.backend.find((backend) => !BACKENDS.includes(backend));
    if (unknown) throw new Error(`unknown backend ${unknown}`);

    if (command === 'selftest') return selftest({ timeout });
    if (command === 'check') return (await run(await buildNative(false), ['check'])).code;
    if (command !== 'scenes' && command !== 'bless') throw new Error(USAGE);
    if (!values.milestone) throw new Error('--milestone is missing');
    const suite = values.milestone;
    const { scene: scenes, backend: backends, release } = values;
    const out = resolve(values.out ?? join(ROOT, 'target/visual', suite.toLowerCase()));
    if (command === 'scenes') return runScenes({ suite, backends, scenes, out, timeout, release });

    const native = await buildNative(release);
    const selection = ['--suite', suite, '--out', out, ...repeat('--scene', scenes)];
    await captureNative(native, [...selection, '--timeout', values.timeout]);
    return (await run(native, ['bless', ...selection, ...(values.replace ? ['--replace'] : [])])).code;
}

main().then(
    (code) => process.exit(code),
    (error) => {
        console.error(error.message);
        process.exit(NO_VERDICT);
    },
);
