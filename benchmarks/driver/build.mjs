// Builds this crate for browsers and the desktop, as applications should be built.

import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, readdirSync } from 'node:fs';
import { copyFile, cp, mkdir, readFile, rename, rm, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { brotliCompressSync, gzipSync } from 'node:zlib';

import { findWasmBindgen, runOrThrow, targetDirectory } from '../../tests/visual/driver/tools.mjs';
import { SPINE_ENABLED } from './cases.mjs';
import { HERE, NPM, OUTPUT, PIXI, ROOT } from './paths.mjs';

const TOOLS = process.env.RPIXI_TOOLS_DIR ?? join(ROOT, '.tools');
const WASM = 'wasm32-unknown-unknown';
/** With `--enable-simd`, it would also accept code that uses SIMD. The compiler is not told to make any. */
const WASM_OPT = [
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

/** The web build of examples/demos. `tests/demos` has one as well, but without the optimizations of a release. */
export const DEMOS = join(OUTPUT, 'demos-web');
/** Draws the pictures of demos on the desktop. A copy, because `tests/demos` builds the same program from newer sources. */
export const DEMO_PICTURES = join(OUTPUT, 'demo-pictures');
const BUILD = join(OUTPUT, 'build.json');

/** Only the benchmarks crate has the optional Spine scene. */
export const featuresFor = (crate) => crate === 'benchmarks' && SPINE_ENABLED ? ['--features', 'spine'] : [];

/** What decides how something is measured, besides the page. */
export const DRIVERS = ['chrome', 'conditions', 'measure', 'pictures', 'recorder'].map((name) => join(HERE, `driver/${name}.mjs`));

/** Builds everything that is measured, and notes what it is made from. Sources can change before it is used. */
export async function buildAll(log = console.log) {
    await rm(BUILD, { force: true });
    const git = (...args) => execFileSync('git', args, { cwd: ROOT, encoding: 'utf8' }).trim();
    const manifest = await readFile(join(ROOT, 'Cargo.toml'), 'utf8');
    const build = {
        commit: git('rev-parse', 'HEAD'),
        hasChanges: git('status', '--porcelain') !== '',
        rustc: (await runOrThrow('rustc', ['--version'], { capture: true })).trim(),
        profile: manifest.match(/\[profile\.wasm-size\][\s\S]*?\n\n(?=# Dep|\[workspace|$)/)?.[0].trim(),
        wasmOpt: WASM_OPT.join(' '),
        hasSimd: WASM_OPT.includes('--enable-simd'),
        spine: SPINE_ENABLED,
    };
    log('Building the scenes for browsers');
    await buildWeb({ directory: webDirectory(false) });
    log('Building the demos for browsers');
    await buildDemos();
    log('Building for the desktop');
    await buildNative();
    // macOS does not run a signed program that was written over.
    await rm(DEMO_PICTURES, { force: true });
    await copyFile(await buildNative({ crate: 'demos' }), DEMO_PICTURES);
    await writeFile(BUILD, JSON.stringify(build));
}

/** What `buildAll` has noted. */
export async function readBuild() {
    if (![BUILD, DEMO_PICTURES].every((file) => existsSync(file))) throw new Error('there is no complete build; run the command build first');
    return checkBuild(JSON.parse(await readFile(BUILD, 'utf8')));
}

/** Builds from before the optional scene was added have the default feature set. */
export function checkBuild(build) {
    if ((build.spine ?? false) !== SPINE_ENABLED) {
        throw new Error('RPIXI_BENCH_SPINE changed since the last build. Run node benchmarks/run.mjs build again.');
    }
    return build;
}

async function buildDemos() {
    await buildWeb({ crate: 'demos', directory: DEMOS });
    await cp(join(ROOT, 'examples/demos/web'), DEMOS, { recursive: true });
    const { initSync, ported } = await import(pathToFileURL(join(DEMOS, 'demos.js')));
    initSync({ module: await readFile(join(DEMOS, 'demos_bg.wasm')) });
    await writeFile(join(DEMOS, 'ported.json'), JSON.stringify(ported()));
}

export async function buildWeb({ crate = 'benchmarks', directory, isDebug = false }) {
    const profile = isDebug ? 'dev' : 'wasm-release';
    const args = ['build', '--locked', '--quiet', '-p', crate, '--target', WASM, '--profile', profile, ...featuresFor(crate)];
    await runOrThrow('cargo', args);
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

export async function buildNative({ crate = 'benchmarks', isDebug = false } = {}) {
    await runOrThrow('cargo', ['build', '--locked', '--quiet', ...(isDebug ? [] : ['--release']), '-p', crate, ...featuresFor(crate)]);
    return nativeProgram({ crate, isDebug });
}

export async function nativeProgram({ crate = 'benchmarks', isDebug = false } = {}) {
    return join(await targetDirectory(), isDebug ? 'debug' : 'release', crate);
}

/**
 * Changes with the content of files, so that results of different builds are never mixed.
 *
 * @param more - what else the result depends on
 */
export async function fingerprint(files, more = '') {
    const hash = createHash('sha256').update(more);
    for (const file of files) hash.update(await readFile(file));
    return hash.digest('hex').slice(0, 16);
}

export function filesBelow(directory) {
    const files = readdirSync(directory, { recursive: true, withFileTypes: true }).filter((entry) => entry.isFile());
    return files.map((entry) => join(entry.parentPath, entry.name)).sort();
}

/** The code of a package that a page loads besides PixiJS. Often more than one file. */
export const packageFiles = (name, npm = NPM) => filesBelow(join(npm, name)).filter((file) => /\.m?js$/.test(file));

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
