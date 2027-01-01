#!/usr/bin/env node
// Ends the GPU process of Chrome while an application draws, and looks whether the picture comes back by itself. In
// contrast to the tests in app/device.rs, the page does nothing for that. This only happens once to each browser, because
// Chrome gives a page no device or context any more after the second time.
//
//     node crates/rpixi/tests/crash-gpu.mjs

import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

import { Chrome } from '../../../tests/visual/driver/chrome.mjs';
import { serve } from '../../../tests/visual/driver/server.mjs';
import { findWasmBindgen, runOrThrow, targetDirectory } from '../../../tests/visual/driver/tools.mjs';

const TARGET = 'wasm32-unknown-unknown';
const EXAMPLE = 'window';
const TIMEOUT_MS = 20_000;

/**
 * Resolves with how long it took until the square turned, as the user sees it. An empty page and one that stands still
 * look the same every time, and a canvas that gets lost or comes back only changes once or twice.
 */
async function waitForMotion(page) {
    const start = performance.now();
    let last;
    let changes = 0;
    while (performance.now() - start < TIMEOUT_MS) {
        // Fails while Chrome has no GPU process.
        const { data } = await page.send('Page.captureScreenshot', { format: 'png' }).catch(() => ({}));
        changes = data === last ? 0 : changes + 1;
        if (changes > 5) return performance.now() - start;
        last = data;
        await sleep(30);
    }
    return null;
}

/** Builds the page that loses its device. */
async function build(directory) {
    await runOrThrow('cargo', ['build', '--quiet', '-p', 'rpixi', '--example', EXAMPLE, '--target', TARGET]);
    const wasm = join(await targetDirectory(), TARGET, 'debug/examples', `${EXAMPLE}.wasm`);
    const options = ['--target', 'web', '--no-typescript', '--out-dir', directory];
    await runOrThrow(findWasmBindgen('wasm-bindgen'), [wasm, ...options]);
    await writeFile(join(directory, 'index.html'), `<!doctype html>
<link rel="icon" href="data:,">
<canvas></canvas>
<script type="module">
    if (location.search === '?webgl2') Object.defineProperty(navigator, 'gpu', { value: undefined });
    (await import('./${EXAMPLE}.js')).default();
</script>`);
}

/** Returns whether the picture came back. */
async function crash(url, backend) {
    const chrome = await Chrome.launch();
    try {
        const page = await chrome.newPage();
        await page.open(`${url}/index.html?${backend}`);
        await page.send('Page.bringToFront');
        if ((await waitForMotion(page)) === null) throw new Error('there is nothing to lose');
        await chrome.send('Browser.crashGpuProcess').catch(() => {});
        // What the page shows until it hears of it does not count.
        await sleep(100);
        const time = await waitForMotion(page);
        console.log(`${backend}: ${time === null ? 'FAILED, no picture' : `ok after ${Math.round(time)} ms`}`);
        if (page.errors.length > 0) console.log(page.errors.join('\n'));
        return time !== null;
    } finally {
        await chrome.close();
    }
}

const directory = await mkdtemp(join(tmpdir(), 'rpixi-crash-'));
let server;
try {
    await build(directory);
    server = await serve({ '/': directory }, '/.');
    for (const backend of ['webgpu', 'webgl2']) {
        if (!(await crash(server.url, backend))) process.exitCode = 1;
    }
} finally {
    await server?.close();
    await rm(directory, { recursive: true });
}
