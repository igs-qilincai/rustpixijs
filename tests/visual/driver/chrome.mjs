// Starts Chrome for Testing with a throwaway profile and talks to it over the DevTools protocol.
// The protocol runs over a pipe, so no debugging port is open while the tests run.

import { spawn } from 'node:child_process';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

import { findChrome } from './tools.mjs';

const FLAGS = [
    '--headless=new',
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
    // The pages come from local servers. Nothing else can be reached, so no test depends on it unnoticed. Servers have
    // to be addressed as 127.0.0.1, since `localhost` is a name like any other here.
    '--host-resolver-rules=MAP * ~NOTFOUND , EXCLUDE 127.0.0.1',
    '--metrics-recording-only',
    '--mute-audio',
    '--password-store=basic',
    '--use-mock-keychain',
];

export class Chrome {
    #process;
    #profile;
    #exited;
    #errors = '';
    #nextId = 1;
    #pending = new Map();
    #listeners = new Set();

    static async launch() {
        const chrome = new Chrome();
        chrome.#profile = await mkdtemp(join(tmpdir(), 'rpixi-chrome-'));
        const args = [...FLAGS, `--user-data-dir=${chrome.#profile}`, 'about:blank'];
        chrome.#process = spawn(findChrome(), args, {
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
        stderr.setEncoding('utf8').on('data', (text) => {
            this.#errors = (this.#errors + text).slice(-4000);
        });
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
            for (const listener of this.#listeners) listener(message);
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

    /** Opens a tab in a context of its own. Otherwise Chrome may put it into a blocked process. */
    async newPage() {
        const { browserContextId } = await this.send('Target.createBrowserContext');
        const target = { url: 'about:blank', browserContextId };
        const { targetId } = await this.send('Target.createTarget', target);
        const { sessionId } = await this.send('Target.attachToTarget', { targetId, flatten: true });
        const page = new Page(this, browserContextId, sessionId);
        this.#listeners.add((message) => {
            if (message.sessionId === sessionId) page.receive(message);
        });
        await Promise.all(['Page', 'Runtime', 'Inspector'].map((d) => page.send(`${d}.enable`)));
        return page;
    }

    async close() {
        const running = () => this.#process.exitCode === null && this.#process.signalCode === null;
        if (this.#process.pid && running()) {
            this.send('Browser.close').catch(() => {});
            const timer = setTimeout(() => this.#process.kill('SIGKILL'), 5000);
            await this.#exited;
            clearTimeout(timer);
        }
        // Helper processes may still write to the profile for a moment.
        await rm(this.#profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    }
}

export class Page {
    #chrome;
    #contextId;
    #sessionId;
    #bindings = new Map();
    /** Rejects as soon as the page can no longer finish what it is doing. */
    #failure = Promise.withResolvers();
    /** Messages the page logged as errors, with those of uncaught exceptions. */
    errors = [];

    constructor(chrome, contextId, sessionId) {
        this.#chrome = chrome;
        this.#contextId = contextId;
        this.#sessionId = sessionId;
        this.#failure.promise.catch(() => {});
    }

    send(method, params) {
        return this.#chrome.send(method, params, this.#sessionId);
    }

    receive({ method, params }) {
        if (method === 'Runtime.exceptionThrown') {
            const { text, exception } = params.exceptionDetails;
            const message = exception?.description ?? `${text} ${exception?.value ?? ''}`;
            this.#fail(message.split('\n')[0]);
        } else if (method === 'Runtime.consoleAPICalled' && params.type === 'error') {
            this.errors.push(params.args.map((a) => a.value ?? a.description).join(' '));
        } else if (method === 'Inspector.targetCrashed') {
            this.#fail('the page crashed');
        } else if (method === 'Runtime.bindingCalled') {
            this.#answer(params);
        }
    }

    #fail(message) {
        this.errors.push(message);
        this.#failure.reject(new Error(this.errors.join('\n')));
    }

    /** Offers `globalThis[name](text)`, which resolves with the JSON result of `handler`. */
    async expose(name, handler) {
        this.#bindings.set(name, handler);
        await this.send('Runtime.addBinding', { name: `${name}__call` });
        const source = `{
            let nextId = 0;
            const calls = globalThis.${name}__calls = new Map();
            globalThis.${name} = (text) => new Promise((resolve, reject) => {
                calls.set(++nextId, { resolve, reject });
                globalThis.${name}__call(JSON.stringify([nextId, text]));
            });
        }`;
        await this.send('Page.addScriptToEvaluateOnNewDocument', { source });
    }

    async #answer({ name, payload, executionContextId }) {
        const base = name.replace(/__call$/, '');
        const [id, text] = JSON.parse(payload);
        let method = 'resolve';
        let value;
        try {
            value = (await this.#bindings.get(base)(text)) ?? null;
        } catch (error) {
            method = 'reject';
            value = error.message;
        }
        const argument = JSON.stringify(value);
        const expression = `{
            const call = ${base}__calls.get(${id});
            ${base}__calls.delete(${id});
            call.${method}(${method === 'reject' ? `new Error(${argument})` : argument});
        }`;
        // The page may have been reloaded in the meantime.
        await this.send('Runtime.evaluate', { expression, contextId: executionContextId }).catch(() => {});
    }

    /** Loads a page and forgets the errors of the one before. */
    async open(url) {
        this.errors = [];
        this.#failure = Promise.withResolvers();
        this.#failure.promise.catch(() => {});
        const { errorText } = await this.send('Page.navigate', { url });
        if (errorText) throw new Error(`${url}: ${errorText}`);
    }

    /** Evaluates an expression, awaits its promise and returns the JSON value. */
    async evaluate(expression, { timeout = 30_000 } = {}) {
        const timer = Promise.withResolvers();
        const handle = setTimeout(
            () => timer.reject(new Error(`no result after ${timeout / 1000} s`)),
            timeout,
        );
        try {
            const result = await Promise.race([
                this.send('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true }),
                this.#failure.promise,
                timer.promise,
            ]);
            if (result.exceptionDetails) {
                const { text, exception } = result.exceptionDetails;
                throw new Error(exception?.description ?? `${text} ${exception?.value ?? ''}`);
            }
            return result.result.value;
        } finally {
            clearTimeout(handle);
        }
    }

    close() {
        const context = { browserContextId: this.#contextId };
        return this.#chrome.send('Target.disposeBrowserContext', context);
    }
}
