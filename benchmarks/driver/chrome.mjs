// Starts Chrome for Testing with a new profile and talks to it over the DevTools protocol. Taken from the one of the
// visual tests, which never has a window. The protocol runs over a pipe, so no debugging port is open.

import { spawn } from 'node:child_process';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { findChrome } from '../../tests/visual/driver/tools.mjs';

const FLAGS = [
    '--remote-debugging-pipe',
    '--no-first-run',
    '--no-default-browser-check',
    '--disable-background-networking',
    '--disable-background-timer-throttling',
    '--disable-backgrounding-occluded-windows',
    '--disable-component-update',
    '--disable-default-apps',
    '--disable-extensions',
    '--disable-renderer-backgrounding',
    '--disable-sync',
    '--force-color-profile=srgb',
    '--force-device-scale-factor=1',
    // Only the local server can be reached, so nothing depends on the network unnoticed.
    '--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE 127.0.0.1',
    '--metrics-recording-only',
    '--mute-audio',
    '--password-store=basic',
    '--use-mock-keychain',
    '--window-position=0,0',
    '--window-size=1400,900',
];
/** Lets pages read timestamps of the GPU with their full precision. */
export const GPU_TIMES = '--enable-webgpu-developer-features';

export class Chrome {
    #process;
    #profile;
    #exited;
    #errors = '';
    #nextId = 1;
    #pending = new Map();
    #listeners = new Map();

    static async launch({ headless = false, flags = [] } = {}) {
        const chrome = new Chrome();
        chrome.#profile = await mkdtemp(join(tmpdir(), 'rpixi-benchmark-'));
        const args = [...FLAGS, ...(headless ? ['--headless=new'] : []), ...flags];
        chrome.#process = spawn(findChrome(), [...args, `--user-data-dir=${chrome.#profile}`, 'about:blank'], {
            stdio: ['ignore', 'ignore', 'pipe', 'pipe', 'pipe'],
        });
        chrome.#listen();
        try {
            chrome.version = (await chrome.send('Browser.getVersion')).product;
        } catch (error) {
            await chrome.close();
            throw error;
        }
        return chrome;
    }

    #listen() {
        const [, , stderr, input, output] = this.#process.stdio;
        stderr.setEncoding('utf8').on('data', (text) => (this.#errors = (this.#errors + text).slice(-4000)));
        input.on('error', () => {}); // The exit below reports a broken pipe.
        let buffered = [];
        output.on('data', (chunk) => {
            for (let end; (end = chunk.indexOf(0)) >= 0; chunk = chunk.subarray(end + 1)) {
                buffered.push(chunk.subarray(0, end));
                this.#receive(JSON.parse(Buffer.concat(buffered).toString('utf8')));
                buffered = [];
            }
            buffered.push(chunk);
        });
        this.#exited = new Promise((resolve) => {
            const finish = (reason) => {
                const error = new Error(`Chrome ${reason}\n${this.#errors}`);
                for (const { reject } of this.#pending.values()) reject(error);
                this.#pending.clear();
                resolve();
            };
            this.#process.on('error', (error) => finish(`did not start: ${error.message}`));
            this.#process.on('exit', (code, signal) => finish(`exited (${signal ?? code})`));
        });
    }

    #receive(message) {
        if (message.id === undefined) {
            this.#listeners.get(message.sessionId)?.(message);
            return;
        }
        const pending = this.#pending.get(message.id);
        this.#pending.delete(message.id);
        if (message.error) pending?.reject(new Error(`${pending.method}: ${message.error.message}`));
        else pending?.resolve(message.result);
    }

    send(method, params = {}, sessionId) {
        const id = this.#nextId++;
        return new Promise((resolve, reject) => {
            if (this.#process.exitCode !== null || this.#process.signalCode !== null) {
                reject(new Error(`${method}: Chrome is not running`));
                return;
            }
            this.#pending.set(id, { method, resolve, reject });
            this.#process.stdio[3].write(`${JSON.stringify({ id, method, params, sessionId })}\0`);
        });
    }

    /**
     * Its processes, each with its `id`, `type`, such as `GPU` and `renderer`, and `cpuTime`, the seconds that all its threads
     * have used of the processor so far.
     */
    async processes() {
        return (await this.send('SystemInfo.getProcessInfo')).processInfo;
    }

    /** Opens a page in the window that is there already, in front of everything else. */
    async openPage() {
        const { targetInfos } = await this.send('Target.getTargets');
        const first = targetInfos.find((info) => info.type === 'page' && info.url === 'about:blank');
        const { targetId } = first ?? (await this.send('Target.createTarget', { url: 'about:blank' }));
        const { sessionId } = await this.send('Target.attachToTarget', { targetId, flatten: true });
        const page = new Page((method, params) => this.send(method, params, sessionId));
        this.#listeners.set(sessionId, (message) => page.receive(message));
        await Promise.all(['Page', 'Runtime', 'Inspector'].map((domain) => page.send(`${domain}.enable`)));
        await page.send('Page.bringToFront');
        return page;
    }

    async close() {
        const isRunning = () => this.#process.exitCode === null && this.#process.signalCode === null;
        if (this.#process.pid && isRunning()) {
            this.send('Browser.close').catch(() => {});
            const timer = setTimeout(() => this.#process.kill('SIGKILL'), 5000);
            await this.#exited;
            clearTimeout(timer);
        }
        // Helper processes may still write to the profile for a moment.
        await rm(this.#profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    }
}

class Page {
    send;
    /** Rejects as soon as the page can no longer finish what it is doing. */
    #failure = Promise.withResolvers();
    /** What the page logged as errors or warnings, and exceptions. */
    messages = [];

    constructor(send) {
        this.send = send;
        this.#failure.promise.catch(() => {});
    }

    receive({ method, params }) {
        if (method === 'Runtime.exceptionThrown') {
            const { text, exception } = params.exceptionDetails;
            this.#fail((exception?.description ?? `${text} ${exception?.value ?? ''}`).split('\n')[0]);
        } else if (method === 'Runtime.consoleAPICalled' && ['error', 'warning'].includes(params.type)) {
            this.messages.push(params.args.map((arg) => arg.value ?? arg.description).join(' '));
        } else if (method === 'Inspector.targetCrashed') {
            this.#fail('the page crashed');
        }
    }

    #fail(message) {
        this.messages.push(message);
        this.#failure.reject(new Error(this.messages.join('\n')));
    }

    async open(url) {
        // What is only different after the # would stay in the page that is there.
        await this.send('Page.navigate', { url: 'about:blank' });
        this.messages = [];
        const { errorText } = await this.send('Page.navigate', { url });
        if (errorText) throw new Error(`${url}: ${errorText}`);
    }

    /** Evaluates an expression, awaits its promise and returns the JSON value. */
    async evaluate(expression, { timeout = 30_000 } = {}) {
        const timer = Promise.withResolvers();
        const handle = setTimeout(
            () => timer.reject(new Error(`no result after ${timeout / 1000} s; ${this.messages.join('\n')}`)),
            timeout,
        );
        try {
            const { result, exceptionDetails } = await Promise.race([
                this.send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }),
                this.#failure.promise,
                timer.promise,
            ]);
            if (exceptionDetails) {
                const { text, exception } = exceptionDetails;
                throw new Error(exception?.description ?? `${text} ${exception?.value ?? ''}`);
            }
            return result.value;
        } finally {
            clearTimeout(handle);
        }
    }
}
