// Starts Chrome with a fresh profile and drives it over the DevTools protocol.
import { spawn } from 'node:child_process';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setTimeout as sleep } from 'node:timers/promises';

import { TOOLS } from './build.mjs';

const EXECUTABLE =
    process.env.CHROME ??
    join(
        TOOLS,
        'chrome-for-testing/chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing',
    );

const FLAGS = [
    '--remote-debugging-port=0',
    '--no-first-run',
    '--no-default-browser-check',
    '--disable-component-update',
    '--disable-sync',
    '--use-mock-keychain',
    '--disable-background-timer-throttling',
    '--disable-backgrounding-occluded-windows',
    '--disable-renderer-backgrounding',
    '--window-size=600,500',
];

const CALL_TIMEOUT_MS = 90_000;

class Connection {
    #socket;
    #nextId = 1;
    #pending = new Map();
    #listeners = [];

    static async open(url) {
        const connection = new Connection();
        connection.#socket = new WebSocket(url);
        await new Promise((resolve, reject) => {
            connection.#socket.onopen = resolve;
            connection.#socket.onerror = () => reject(new Error('cannot connect to Chrome'));
        });
        connection.#socket.onmessage = ({ data }) => connection.#receive(JSON.parse(data));
        connection.#socket.onclose = () => {
            for (const { reject } of connection.#pending.values()) {
                reject(new Error('the connection to Chrome was closed'));
            }
        };
        return connection;
    }

    #receive(message) {
        if (message.id === undefined) {
            this.#listeners.forEach((listener) => listener(message));
            return;
        }
        const { resolve, reject, method } = this.#pending.get(message.id);
        this.#pending.delete(message.id);
        if (message.error) reject(new Error(`${method}: ${message.error.message}`));
        else resolve(message.result);
    }

    send(method, params = {}, sessionId = undefined) {
        const id = this.#nextId++;
        this.#socket.send(JSON.stringify({ id, method, params, sessionId }));
        return new Promise((resolve, reject) => this.#pending.set(id, { resolve, reject, method }));
    }

    onEvent(listener) {
        this.#listeners.push(listener);
    }

    close() {
        this.#socket.close();
    }
}

async function devToolsUrl(profile, process) {
    for (let attempt = 0; attempt < 200; attempt++) {
        if (process.exitCode !== null) throw new Error(`Chrome exited with ${process.exitCode}`);
        try {
            const [port, path] = (await readFile(join(profile, 'DevToolsActivePort'), 'utf8')).split('\n');
            return `ws://127.0.0.1:${port}${path}`;
        } catch {
            await sleep(50);
        }
    }
    throw new Error('Chrome did not open its DevTools port');
}

/** The kinds of windows to test: whether they are headless. */
export const WINDOWS = process.env.HEADLESS_ONLY ? [true] : [true, false];

/** Runs `use(browser)` and shuts Chrome down afterwards, whatever happens. */
export async function withChrome({ headless = true, flags = [] }, use) {
    const profile = await mkdtemp(join(tmpdir(), 'rpixi-chrome-'));
    const process = spawn(
        EXECUTABLE,
        [...FLAGS, ...(headless ? ['--headless=new'] : []), ...flags, `--user-data-dir=${profile}`, 'about:blank'],
        { stdio: 'ignore' },
    );
    const exited = new Promise((resolve, reject) => {
        process.on('exit', resolve);
        process.on('error', reject);
    });
    try {
        const connection = await Promise.race([
            devToolsUrl(profile, process).then(Connection.open),
            exited.then(() => Promise.reject(new Error('Chrome exited early'))),
        ]);
        try {
            return await use(new Browser(connection));
        } finally {
            connection.close();
        }
    } finally {
        process.kill();
        await exited.catch(() => {});
        await rm(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
    }
}

class Browser {
    #connection;

    constructor(connection) {
        this.#connection = connection;
    }

    async version() {
        return (await this.#connection.send('Browser.getVersion')).product;
    }

    /** Fails on purpose: Chrome answers no more once its GPU process is gone. */
    crashGpuProcess() {
        this.#connection.send('Browser.crashGpuProcess').catch(() => {});
    }

    /** Opens `url`. `preload` is a function that runs in the page before anything else. */
    async open(url, preload = undefined) {
        const connection = this.#connection;
        const { targetId } = await connection.send('Target.createTarget', { url: 'about:blank' });
        const { sessionId } = await connection.send('Target.attachToTarget', { targetId, flatten: true });
        const messages = [];
        const loaded = new Promise((resolve) => {
            connection.onEvent(({ method, params, sessionId: source }) => {
                if (source !== sessionId) return;
                if (method === 'Page.loadEventFired') resolve();
                if (method === 'Runtime.consoleAPICalled' && ['error', 'warning'].includes(params.type)) {
                    messages.push(params.args.map((arg) => arg.value ?? arg.description).join(' ').split('\n')[0]);
                }
                if (method === 'Runtime.exceptionThrown') {
                    messages.push(params.exceptionDetails.exception?.description ?? params.exceptionDetails.text);
                }
            });
        });
        const send = (method, params) => connection.send(method, params, sessionId);
        await send('Page.enable');
        await send('Runtime.enable');
        if (preload) await send('Page.addScriptToEvaluateOnNewDocument', { source: `(${preload})()` });
        await send('Page.navigate', { url });
        await loaded;
        return {
            /** Console errors and warnings so far. */
            messages,
            /** Calls a function in the page and returns what it resolves to. */
            async call(fn, ...args) {
                const { result, exceptionDetails } = await Promise.race([
                    send('Runtime.evaluate', {
                        expression: `(${fn})(...${JSON.stringify(args)})`,
                        awaitPromise: true,
                        returnByValue: true,
                    }),
                    sleep(CALL_TIMEOUT_MS, undefined, { ref: false }).then(() => {
                        throw new Error(`the page did not answer; its console: ${messages.join('\n')}`);
                    }),
                ]);
                if (exceptionDetails) {
                    throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
                }
                return result.value;
            },
            async screenshot() {
                return Buffer.from((await send('Page.captureScreenshot')).data, 'base64');
            },
            close: () => connection.send('Target.closeTarget', { targetId }),
        };
    }
}
