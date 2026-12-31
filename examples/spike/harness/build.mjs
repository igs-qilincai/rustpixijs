// Builds the spike for the desktop and the browser.
import { execFile } from 'node:child_process';
import { mkdir, rm } from 'node:fs/promises';
import { homedir } from 'node:os';
import { delimiter, join } from 'node:path';
import { promisify } from 'node:util';

export const ROOT = join(import.meta.dirname, '../../..');
export const TOOLS = process.env.RPIXI_TOOLS ?? join(ROOT, '.tools');
export const OUTPUT = join(ROOT, 'target/spike');
export const WEB_BUILDS = join(OUTPUT, 'web');

export const VARIANTS = {
    both: ['webgpu', 'webgl'],
    webgpu: ['webgpu'],
    webgl: ['webgl'],
};

export const WASM_OPT_LEVEL = { z: '-Oz', s: '-Os', 3: '-O3' };
const WASM_FEATURES = [
    '--enable-bulk-memory',
    '--enable-multivalue',
    '--enable-mutable-globals',
    '--enable-nontrapping-float-to-int',
    '--enable-reference-types',
    '--enable-sign-ext',
];

const PATH = [process.env.PATH, join(homedir(), '.cargo/bin')].join(delimiter);

export async function run(command, args, env = {}) {
    const { stdout } = await promisify(execFile)(command, args, {
        cwd: ROOT,
        env: { ...process.env, PATH, ...env },
        maxBuffer: 1 << 28,
    });
    return stdout;
}

/** Runs the desktop binary and parses the JSON lines it prints. */
export async function runDesktop(...args) {
    const stdout = await run(join(ROOT, 'target/release/spike'), args);
    return stdout.trim().split('\n').map((line) => JSON.parse(line));
}

export const buildDesktop = () => run('cargo', ['build', '--release', '--locked', '-p', 'spike']);

/**
 * Builds one variant with the wasm-size profile and returns the files of each stage.
 * `names` keeps function names, which the size breakdown needs.
 */
export async function buildWeb(variant, { optLevel = 'z', names = false } = {}) {
    const id = [variant, `o${optLevel}`, ...(names ? ['names'] : [])].join('-');
    const directory = join(WEB_BUILDS, id);
    // Scripts of crates are stored under names that can change.
    await rm(directory, { recursive: true, force: true });
    await mkdir(directory, { recursive: true });
    const target = 'wasm32-unknown-unknown';
    await run(
        'cargo',
        [
            'build', '--locked', '-p', 'spike', '--target', target, '--profile', 'wasm-size',
            '--no-default-features', '--features', VARIANTS[variant].join(','),
        ],
        {
            CARGO_PROFILE_WASM_SIZE_OPT_LEVEL: optLevel,
            CARGO_PROFILE_WASM_SIZE_STRIP: names ? 'none' : 'symbols',
        },
    );
    await run(join(TOOLS, 'bin/wasm-bindgen'), [
        '--target', 'web', '--no-typescript', '--out-dir', directory, '--out-name', 'spike',
        join(ROOT, 'target', target, 'wasm-size/spike.wasm'),
    ]);
    const bindgen = join(directory, 'spike_bg.wasm');
    const optimized = join(directory, 'spike_opt.wasm');
    await run(join(TOOLS, 'binaryen/bin/wasm-opt'), [
        WASM_OPT_LEVEL[optLevel], ...WASM_FEATURES, ...(names ? ['-g'] : []), bindgen, '-o', optimized,
    ]);
    return { id, directory, bindgen, optimized };
}
