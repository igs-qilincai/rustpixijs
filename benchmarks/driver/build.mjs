// Builds this crate for browsers and the desktop, as applications should be built.

import { createHash } from 'node:crypto';
import { existsSync } from 'node:fs';
import { mkdir, readFile, rename, rm } from 'node:fs/promises';
import { join } from 'node:path';
import { brotliCompressSync, gzipSync } from 'node:zlib';

import { findWasmBindgen, runOrThrow, targetDirectory } from '../../tests/visual/driver/tools.mjs';
import { OUTPUT, PIXI, ROOT } from './paths.mjs';

const TOOLS = process.env.RPIXI_TOOLS_DIR ?? join(ROOT, '.tools');
const WASM = 'wasm32-unknown-unknown';
/** Written into the report. The levels of each crate are in the profile in Cargo.toml. */
export const WASM_OPT = [
    '-Oz',
    '--enable-bulk-memory',
    '--enable-multivalue',
    '--enable-mutable-globals',
    '--enable-nontrapping-float-to-int',
    '--enable-reference-types',
    '--enable-sign-ext',
];

/** A debug build is only good for tests, which do not look at times. */
export const webDirectory = (isDebug) => join(OUTPUT, isDebug ? 'web-debug' : 'web');

export async function buildWeb({ crate = 'benchmarks', directory, isDebug = false }) {
    const profile = isDebug ? 'dev' : 'wasm-release';
    await runOrThrow('cargo', ['build', '--locked', '--quiet', '-p', crate, '--bin', crate, '--target', WASM, '--profile', profile]);
    const built = join(await targetDirectory(), WASM, isDebug ? 'debug' : profile, `${crate}.wasm`);
    // Scripts of crates are stored under names that can change.
    await rm(directory, { recursive: true, force: true });
    await mkdir(directory, { recursive: true });
    await runOrThrow(findWasmBindgen('wasm-bindgen'), ['--target', 'web', '--no-typescript', '--out-dir', directory, built]);
    if (isDebug) return;
    const wasm = join(directory, `${crate}_bg.wasm`);
    const optimized = join(directory, 'optimized.wasm');
    await runOrThrow(wasmOpt(), [...WASM_OPT, wasm, '-o', optimized]);
    await rename(optimized, wasm);
}

function wasmOpt() {
    const path = join(TOOLS, 'binaryen/bin/wasm-opt');
    if (!existsSync(path)) throw new Error('wasm-opt is missing; set RPIXI_TOOLS_DIR');
    return path;
}

export async function buildNative({ crate = 'benchmarks' } = {}) {
    await runOrThrow('cargo', ['build', '--locked', '--quiet', '--release', '-p', crate]);
    return nativeProgram(crate);
}

export const nativeProgram = async (crate = 'benchmarks') => join(await targetDirectory(), 'release', crate);

/** Changes with the content of files, so that results of different builds are never mixed. */
export async function fingerprint(files) {
    const hash = createHash('sha256');
    for (const file of files) hash.update(await readFile(file));
    return hash.digest('hex').slice(0, 16);
}

/** How much has to be loaded, by kind of compression. */
export async function sizes() {
    const web = webDirectory(false);
    const measure = async (file) => {
        const content = await readFile(file);
        return { raw: content.length, gzip: gzipSync(content, { level: 9 }).length, brotli: brotliCompressSync(content).length };
    };
    return {
        'rpixi: WASM': await measure(join(web, 'benchmarks_bg.wasm')),
        'rpixi: JS': await measure(join(web, 'benchmarks.js')),
        'PixiJS: pixi.min.mjs': await measure(join(PIXI, 'pixi.min.mjs')),
    };
}
