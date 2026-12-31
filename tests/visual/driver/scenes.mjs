// Draws the scenes of a suite in Chrome and stores the captures where the judge expects them.

import { mkdir, rm, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';

import { Chrome } from './chrome.mjs';
import { serve } from './server.mjs';
import { HARNESS, UPSTREAM } from './tools.mjs';

const UPLOADS = '/captures/';

/**
 * @param jobs - `[id, isControl]` pairs by backend
 * @returns the version of the browser
 */
export async function captureInChrome({ suite, jobs, pkg, out, fault, timeout }) {
    const store = join(out, 'captures');
    const save = async (name, data) => {
        const path = join(store, name);
        await mkdir(dirname(path), { recursive: true });
        await writeFile(path, data);
    };
    const mounts = { '/pkg/': pkg, '/driver/': join(HARNESS, 'driver'), '/reference/': UPSTREAM };
    const server = await serve(mounts, (path, body) => save(path.slice(UPLOADS.length), body));
    let chrome;
    try {
        chrome = await Chrome.launch();
        for (const [backend, list] of Object.entries(jobs)) {
            await rm(join(store, backend), { recursive: true, force: true });
            const page = await chrome.newPage();
            const url = `${server.url}/driver/page.html`;
            await openPage(page, url, timeout);
            for (const [id, control] of list) {
                const name = `${backend}/${id}${control ? '@control' : ''}`;
                const upload = `${UPLOADS}${name}.rgba`;
                const job = JSON.stringify({ suite, id, control, backend, fault, upload });
                let record;
                try {
                    record = await page.evaluate(`rpixiCapture(${job})`, { timeout });
                } catch (error) {
                    // Rust panics come with the stack of the generated code.
                    const message = error.message.split('\n\nStack:')[0];
                    record = JSON.stringify({ failed: { message } });
                    // A panic leaves the module unusable, and a scene that hangs may still draw.
                    await openPage(page, url, timeout);
                }
                if (record) await save(`${name}.json`, record);
            }
            await page.close();
        }
        return chrome.version;
    } finally {
        await chrome?.close();
        await server.close();
    }
}

async function openPage(page, url, timeout) {
    await page.open(url);
    const loaded = `new Promise((resolve) => {
        const check = () => globalThis.rpixiCapture ? resolve(true) : setTimeout(check, 10);
        check();
    })`;
    await page.evaluate(loaded, { timeout });
}
