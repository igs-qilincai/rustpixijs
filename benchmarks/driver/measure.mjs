// Measures one job in one group: in a new Chrome, or in a process of its own on the desktop.

import { spawn } from 'node:child_process';
import { readFile, rm } from 'node:fs/promises';
import { join } from 'node:path';

import { Chrome, GPU_TIMES } from './chrome.mjs';
import { pathOf } from './cases.mjs';
import { steadyMemoryOf } from './conditions.mjs';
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

    /** @param job - see page/main.js, without the group. `files` are those of scene.json */
    run(group, { files = {}, ...job }) {
        if (!isNative(group)) return this.#runWeb({ ...job, files: Object.keys(files), ...GROUPS[group] });
        const paths = Object.entries(files).map(([name, file]) => [name, pathOf(file)]);
        return this.#runNative({ ...job, files: Object.fromEntries(paths) });
    }

    async #runWeb(job) {
        const isShared = ['draws', 'picture'].includes(job.metric);
        const chrome = isShared ? await this.#share() : await this.#launch(job.metric === 'gpu' ? [GPU_TIMES] : []);
        try {
            const page = (chrome.page ??= await chrome.openPage());
            await page.open(`${this.#server.url}/page/index.html#${encodeURIComponent(JSON.stringify(job))}`);
            const result = await page.evaluate(RESULT, { timeout: TIMEOUT });
            if (page.messages.length > 0) result.messages = page.messages;
            if (job.metric === 'time' && job.processes) result.used = await measureProcesses(chrome, page);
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
        const result = await runNative(this.#native, [JSON.stringify(job)]);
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

/** Runs the desktop program, which prints its result last. If it says that it is ready, its memory is measured first. */
export async function runNative(program, args, { timeout = TIMEOUT } = {}) {
    const child = spawn(program, args, { stdio: ['pipe', 'pipe', 'pipe'] });
    let [output, errors, used, isLate] = ['', '', undefined, false];
    const timer = setTimeout(() => {
        isLate = true;
        child.kill('SIGKILL');
    }, timeout);
    child.stderr.setEncoding('utf8').on('data', (text) => (errors = (errors + text).slice(-4000)));
    child.stdout.setEncoding('utf8').on('data', (text) => {
        output += text;
        if (used || !output.startsWith('ready\n')) return;
        used = steadyMemoryOf(child.pid).finally(() => child.stdin.end('\n'));
    });
    child.stdin.on('error', () => {}); // The exit below reports a broken pipe.
    const code = await new Promise((resolve, reject) => {
        child.on('error', reject);
        child.on('close', resolve);
    }).finally(() => clearTimeout(timer));
    if (isLate) throw new Error(`no result after ${timeout / 1000} s; ${errors.trim()}`);
    if (code !== 0) throw new Error(`the desktop program failed: ${errors.trim()}`);
    const result = JSON.parse(output.trim().split('\n').at(-1));
    if (used) result.processes = { desktop: await used };
    // What it logs is a warning or an error.
    if (errors.trim()) result.messages = [errors.trim()];
    return result;
}

/** What the processes of Chrome use of the processor for each frame, in milliseconds. Other frames than those before. */
async function measureProcesses(chrome, page) {
    const before = await chrome.processes();
    const { frames, frameMs } = await page.evaluate('globalThis.drawRelaxed()', { timeout: TIMEOUT });
    const { page: ofPage, gpu } = usedBetween(before, await chrome.processes());
    return { frames, frameMs, page: ofPage / frames, gpu: gpu / frames };
}

/**
 * The milliseconds of the processor that the process of the page and that for the GPU used, with all their threads. The
 * page is the only one, so the renderer that used most is that of the page.
 *
 * @param before - from `Chrome.processes`, like `after`
 */
export function usedBetween(before, after) {
    const earlier = new Map(before.map(({ id, cpuTime }) => [id, cpuTime]));
    const [page, gpu] = ['renderer', 'GPU'].map((type) => {
        const own = after.filter((one) => one.type === type && earlier.has(one.id));
        if (own.length === 0) throw new Error(`there is another process now, ${type}`);
        return 1000 * Math.max(...own.map(({ id, cpuTime }) => cpuTime - earlier.get(id)));
    });
    return { page, gpu };
}

/**
 * What the system says. `performance.measureUserAgentSpecificMemory()` does not count the memory of WASM. The page is the
 * only one, so the largest renderer is that of the page.
 */
async function processMemory(chrome) {
    const processes = await chrome.processes();
    const [renderers, gpu] = await Promise.all(
        ['renderer', 'GPU'].map(async (type) => {
            const ids = processes.filter((one) => one.type === type).map(({ id }) => id);
            const sizes = await Promise.all(ids.map(steadyMemoryOf));
            return Math.max(...sizes.filter(Boolean));
        }),
    );
    return { renderer: renderers, gpu };
}
