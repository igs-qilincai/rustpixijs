// Measures one job in one group: in a new Chrome, or in a process of its own on the desktop.

import { spawn } from 'node:child_process';
import { readFile, rm } from 'node:fs/promises';
import { join } from 'node:path';

import { Chrome, GPU_TIMES } from './chrome.mjs';
import { memoryOf } from './conditions.mjs';
import { GROUPS, isNative } from './groups.mjs';
import { OUTPUT } from './paths.mjs';

const TIMEOUT = 5 * 60_000;

/** Waits for what page/main.js measures. */
const RESULT = `(async () => {
    while (!globalThis.benchmark) await new Promise((resolve) => setTimeout(resolve, 20));
    return globalThis.benchmark;
})()`;

export class Bench {
    #server;
    #native;
    #headless;
    /** Used again for jobs that are not timed. */
    #shared;

    /**
     * @param server - from server.mjs
     * @param native - the path of the desktop program
     */
    constructor({ server, native, headless }) {
        this.#server = server;
        this.#native = native;
        this.#headless = headless;
    }

    /** @param job - see page/main.js, without the group */
    run(group, job) {
        return isNative(group) ? this.#runNative(job) : this.#runWeb({ ...job, ...GROUPS[group] });
    }

    async #runWeb(job) {
        const isShared = ['draws', 'picture'].includes(job.metric);
        const chrome = isShared ? await this.#share() : await this.#launch(job.metric === 'gpu' ? [GPU_TIMES] : []);
        try {
            const page = (chrome.page ??= await chrome.openPage());
            await page.open(`${this.#server.url}/page/index.html#${encodeURIComponent(JSON.stringify(job))}`);
            const result = await page.evaluate(RESULT, { timeout: TIMEOUT });
            if (page.messages.length > 0) result.messages = page.messages;
            if (job.metric === 'memory') {
                // Otherwise it would be chance how much garbage there still is.
                await page.send('HeapProfiler.collectGarbage');
                result.processes = await processMemory(chrome);
            }
            if (job.metric === 'picture') {
                result.pixels = this.#server.uploads.get('picture');
                this.#server.uploads.delete('picture');
            }
            return result;
        } catch (error) {
            // The next job would suffer from what has happened.
            if (isShared) await this.close();
            throw error;
        } finally {
            if (!isShared) await chrome.close();
        }
    }

    #launch(flags = []) {
        return Chrome.launch({ headless: this.#headless, flags });
    }

    async #share() {
        this.#shared ??= await this.#launch();
        return this.#shared;
    }

    async version() {
        return (await this.#share()).version;
    }

    async #runNative(job) {
        if (job.metric === 'picture') job = { ...job, file: join(OUTPUT, 'native.rgba') };
        const child = spawn(this.#native, [JSON.stringify(job)], { stdio: ['pipe', 'pipe', 'pipe'] });
        const timer = setTimeout(() => child.kill('SIGKILL'), TIMEOUT);
        let [output, errors, used] = ['', '', undefined];
        child.stderr.setEncoding('utf8').on('data', (text) => (errors = (errors + text).slice(-4000)));
        child.stdout.setEncoding('utf8').on('data', (text) => {
            output += text;
            if (used || !output.startsWith('ready\n')) return;
            used = memoryOf(child.pid).finally(() => child.stdin.end('\n'));
        });
        child.stdin.on('error', () => {}); // The exit below reports a broken pipe.
        const code = await new Promise((resolve, reject) => {
            child.on('error', reject);
            child.on('close', resolve);
        });
        clearTimeout(timer);
        if (code !== 0) throw new Error(`the desktop program failed: ${errors.trim()}`);
        const result = JSON.parse(output.trim().split('\n').at(-1));
        if (used) result.processes = { desktop: await used };
        if (job.file) {
            result.pixels = await readFile(job.file);
            await rm(job.file);
        }
        return result;
    }

    async close() {
        const shared = this.#shared;
        this.#shared = undefined;
        await shared?.close();
    }
}

/**
 * What the system says. `performance.measureUserAgentSpecificMemory()` does not count the memory of WASM. The page is the
 * only one, so the largest renderer is that of the page.
 */
async function processMemory(chrome) {
    const [renderers, gpu] = await Promise.all(
        ['renderer', 'GPU'].map(async (type) => {
            const sizes = await Promise.all((await chrome.processes(type)).map(memoryOf));
            return Math.max(...sizes.filter(Boolean));
        }),
    );
    return { renderer: renderers, gpu };
}
