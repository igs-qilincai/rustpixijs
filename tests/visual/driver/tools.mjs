// Finds the pinned tools. Nothing is looked up in the user's own applications.

import { spawn } from 'node:child_process';
import { existsSync, readdirSync } from 'node:fs';
import { homedir } from 'node:os';
import { delimiter, join, resolve } from 'node:path';

export const HARNESS = resolve(import.meta.dirname, '..');
export const ROOT = resolve(HARNESS, '../..');

const TOOLS = process.env.RPIXI_TOOLS_DIR ?? join(ROOT, '.tools');
const REFERENCE = process.env.RPIXI_REFERENCE_DIR ?? join(ROOT, 'reference');

/** The upstream checkout, from which scenes load their assets. */
export const UPSTREAM = join(REFERENCE, 'pixijs');

function require(path, variable) {
    if (!path || !existsSync(path)) {
        throw new Error(`${path ?? 'the tool'} does not exist; set ${variable}`);
    }
    return path;
}

export function findChrome() {
    if (process.env.RPIXI_CHROME) return require(process.env.RPIXI_CHROME, 'RPIXI_CHROME');
    const directory = require(join(TOOLS, 'chrome-for-testing'), 'RPIXI_TOOLS_DIR');
    const executables = {
        darwin: 'Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing',
        linux: 'chrome',
        win32: 'chrome.exe',
    };
    const platform = readdirSync(directory).find((name) => name.startsWith('chrome-'));
    const path = platform && join(directory, platform, executables[process.platform] ?? 'chrome');
    return require(path, 'RPIXI_CHROME');
}

/** `wasm-bindgen` or `wasm-bindgen-test-runner`. */
export function findWasmBindgen(name) {
    const file = process.platform === 'win32' ? `${name}.exe` : name;
    return require(join(TOOLS, 'bin', file), 'RPIXI_TOOLS_DIR');
}

/** Runs a program with inherited output and resolves with its exit code. */
export function run(program, args, { env, capture = false } = {}) {
    const cargoBin = join(process.env.CARGO_HOME ?? join(homedir(), '.cargo'), 'bin');
    const child = spawn(program, args, {
        cwd: ROOT,
        env: { ...process.env, PATH: `${process.env.PATH}${delimiter}${cargoBin}`, ...env },
        stdio: ['ignore', capture ? 'pipe' : 'inherit', 'inherit'],
    });
    let output = '';
    child.stdout?.setEncoding('utf8').on('data', (text) => {
        output += text;
    });
    return new Promise((done, fail) => {
        child.on('error', fail);
        child.on('close', (code) => done({ code: code ?? 1, output }));
    });
}

/** Builds a binary for the browser. Its modules go into `directory`. */
export async function buildWeb({ crate, bin, release, directory }) {
    const target = 'wasm32-unknown-unknown';
    const args = ['build', '--quiet', '-p', crate, '--bin', bin, '--target', target];
    await runOrThrow('cargo', [...args, ...(release ? ['--release'] : [])]);
    const wasm = join(await targetDirectory(), target, release ? 'release' : 'debug', `${bin}.wasm`);
    const options = ['--target', 'web', '--no-typescript', '--out-dir', directory];
    await runOrThrow(findWasmBindgen('wasm-bindgen'), [wasm, ...options]);
}

export async function targetDirectory() {
    const args = ['metadata', '--no-deps', '--format-version', '1'];
    return JSON.parse(await runOrThrow('cargo', args, { capture: true })).target_directory;
}

export async function runOrThrow(program, args, options) {
    const { code, output } = await run(program, args, options);
    if (code !== 0) throw new Error(`${program} ${args[0]} failed with exit code ${code}`);
    return output;
}
