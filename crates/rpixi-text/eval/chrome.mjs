// Runs the pages in this directory in Chrome for Testing.
//
// CHROME overrides the browser expected in .tools.

import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const crate = fileURLToPath(new URL('..', import.meta.url));
export const root = resolve(crate, '../..');
const chrome = process.env.CHROME ?? join(root, '.tools/chrome-for-testing/chrome-mac-arm64',
    'Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing');

/** Serves what `find` returns for a name: a path, or `undefined`. */
export async function serve(find) {
    const types = { html: 'text/html', js: 'text/javascript', mjs: 'text/javascript', wasm: 'application/wasm' };
    const server = createServer((request, response) => {
        const name = new URL(request.url, 'http://localhost').pathname.slice(1).replaceAll('/', '');

        try {
            const body = readFileSync(find(name));

            // Isolated pages get a precise clock.
            response.writeHead(200, {
                'content-type': types[name.split('.').pop()] ?? 'application/octet-stream',
                'cross-origin-opener-policy': 'same-origin',
                'cross-origin-embedder-policy': 'require-corp',
            });
            response.end(body);
        } catch {
            response.writeHead(404).end();
        }
    });

    await new Promise((done) => server.listen(0, '127.0.0.1', done));

    return server;
}

/** Minimal DevTools protocol client. */
async function connect(url) {
    const socket = new WebSocket(url);
    const pending = new Map();
    let id = 0;

    await new Promise((done, fail) => {
        socket.onopen = done;
        socket.onerror = () => fail(new Error('cannot connect to Chrome'));
    });
    socket.onmessage = ({ data }) => {
        const message = JSON.parse(data);

        pending.get(message.id)?.(message);
        pending.delete(message.id);
    };

    return {
        close: () => socket.close(),
        send: (method, params = {}, sessionId) => new Promise((done, fail) => {
            pending.set(++id, ({ result, error }) => (error ? fail(new Error(error.message)) : done(result)));
            socket.send(JSON.stringify({ id, method, params, sessionId }));
        }),
    };
}

/** Opens a page in a window-less Chrome with a new profile and returns what its `evaluation` resolves to. */
export async function runInChrome(url) {
    const profile = mkdtempSync(join(tmpdir(), 'rpixi-text-eval-'));
    const browser = spawn(chrome, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`,
        '--no-first-run', '--no-default-browser-check', '--disable-background-networking',
        '--disable-component-update', '--disable-sync', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });

    try {
        const endpoint = await new Promise((done, fail) => {
            let log = '';

            browser.on('exit', () => fail(new Error(`Chrome exited early\n${log}`)));
            browser.stderr.on('data', (chunk) => {
                log += chunk;
                const match = log.match(/DevTools listening on (ws:\S+)/);

                if (match) done(match[1]);
            });
        });
        const client = await connect(endpoint);
        const version = await client.send('Browser.getVersion');
        const { targetId } = await client.send('Target.createTarget', { url });
        const { sessionId } = await client.send('Target.attachToTarget', { targetId, flatten: true });
        let result;

        // The script may not have run yet when the target is attached, or there is not even a page.
        do {
            result = await client.send('Runtime.evaluate', {
                expression: 'globalThis.evaluation ?? new Promise((r) => setTimeout(r, 100))',
                awaitPromise: true, returnByValue: true,
            }, sessionId).catch((error) => {
                if (!error.message.includes('execution context')) throw error;
            });
        } while (!result || (!result.exceptionDetails && result.result.value === undefined));

        if (result.exceptionDetails) {
            throw new Error(result.exceptionDetails.exception?.description ?? result.exceptionDetails.text);
        }
        const exited = new Promise((done) => browser.once('exit', done));

        browser.removeAllListeners('exit').once('exit', () => {});
        await Promise.race([client.send('Browser.close').catch(() => {}), exited]);

        return { browser: version.product, ...result.result.value };
    } finally {
        if (browser.exitCode === null) {
            const exited = new Promise((done) => browser.once('exit', done));

            browser.kill();
            await exited;
        }
        rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 });
    }
}
