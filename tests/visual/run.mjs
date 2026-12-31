#!/usr/bin/env node
// Entry point of the visual harness; see README.md.

import { mkdir, mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { parseArgs } from 'node:util';

import { captureInChrome } from './driver/scenes.mjs';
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
    await rm(out, { recursive: true, force: true });
    await mkdir(out, { recursive: true });
    const selection = ['--suite', suite, '--out', out, ...repeat('--scene', scenes)];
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

/**
 * Runs the scenes of the test double, first untouched and then with every defect it can show. Each
 * defect must fail every scene it affects, on every backend, and must be reported for what it is.
 */
async function selftest({ timeout }) {
    const directory = await mkdtemp(join(tmpdir(), 'rpixi-selftest-'));
    const problems = [];
    try {
        const pkg = join(directory, 'pkg');
        const builds = { native: await buildNative(false), pkg };
        await buildWeb(false, pkg);
        const attempt = async (name, options = {}) => {
            console.log(`\n==> self-test: ${name}`);
            const out = join(directory, name);
            const code = await runScenes({
                suite: 'selftest',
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

        const healthy = await attempt('healthy');
        const drawn = new Set(healthy.rows.map((row) => row.id)).size;
        if (healthy.code !== 0 || drawn === 0 || healthy.rows.length !== drawn * BACKENDS.length) {
            problems.push('healthy: expected every scene to pass on every backend');
        }

        const faults = {
            blank: /single color|guard/,
            shift: /pixels differ|guard/,
            recolor: /pixels differ|guard/,
            resize: /^size is/,
            error: /injected error/,
            panic: /injected panic/,
            hang: /no result after/,
            fallback: /was drawn with/,
        };
        // An empty picture stays empty when it is moved. Recoloring the whole output is visible.
        const unaffected = { shift: ['double-hidden'] };
        for (const [fault, reason] of Object.entries(faults)) {
            const options = { fault };
            if (fault === 'hang') options.timeout = 1000;
            const { code, rows } = await attempt(fault, options);
            if (code !== 1) problems.push(`${fault}: exit code is ${code}, expected 1`);
            if (rows.length === 0) problems.push(`${fault}: there is no report`);
            for (const { id, backend, failures } of rows) {
                const affected = !unaffected[fault]?.includes(id);
                if (affected !== failures.some((failure) => reason.test(failure))) {
                    const found = failures.join('; ') || 'passed';
                    problems.push(`${fault}: ${id} on ${backend}: ${found}`);
                }
            }
        }

        const unknown = await attempt('unknown-scene', { scenes: ['no-such-scene'] });
        if (unknown.code !== NO_VERDICT) problems.push('unknown-scene: expected no verdict');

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

function testInChrome(args, options) {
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
