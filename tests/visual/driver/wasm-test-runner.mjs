// The runner cargo starts for every test binary built for wasm32: `wasm-test-runner.mjs <file> [args]`.
//
// wasm-bindgen-test-runner prepares and serves the test page, but can only drive a browser through
// WebDriver. In its interactive mode it leaves that to someone else, which is Chrome for Testing here.

import { spawn } from 'node:child_process';
import { appendFileSync } from 'node:fs';
import http from 'node:http';
import { createServer } from 'node:net';

import { Chrome } from './chrome.mjs';
import { sendInput } from './input.mjs';
import { findWasmBindgen } from './tools.mjs';

const TIMEOUT = Number(process.env.RPIXI_TEST_TIMEOUT ?? 300) * 1000;

async function freePort() {
    const server = createServer();
    await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
    const { port } = server.address();
    await new Promise((resolve) => server.close(resolve));
    return port;
}

/** Starts the test server. Resolves with its URL, or with null if the file has no matching tests. */
function startServer(address) {
    const server = spawn(findWasmBindgen('wasm-bindgen-test-runner'), process.argv.slice(2), {
        env: {
            ...process.env,
            NO_HEADLESS: '1',
            WASM_BINDGEN_USE_BROWSER: '1',
            WASM_BINDGEN_TEST_ADDRESS: address,
        },
        stdio: ['ignore', 'pipe', 'inherit'],
    });
    let output = '';
    const url = new Promise((resolve, reject) => {
        server.on('error', reject);
        server.stdout.setEncoding('utf8').on('data', (text) => {
            output += text;
            if (output.includes(`http://${address}`)) resolve(`http://${address}/`);
        });
        server.on('close', (code) => {
            if (code === 0) {
                process.stdout.write(output);
                resolve(null);
            } else {
                reject(new Error(`wasm-bindgen-test-runner failed (${code})\n${output}`));
            }
        });
    });
    return { server, url };
}

/**
 * Passes requests on, each over a connection of its own. The test server uses tiny_http 0.12, which can leave
 * a connection waiting for ever if others arrive at the same time and stay open.
 */
async function startProxy(target) {
    const { hostname, port } = new URL(target);
    const proxy = http.createServer((request, response) => {
        const { url: path, method, headers } = request;
        headers.connection = 'close';
        const forwarded = http.request({ hostname, port, path, method, headers, agent: false }, (answer) => {
            const { connection, ...rest } = answer.headers;
            response.writeHead(answer.statusCode, rest);
            answer.pipe(response);
        });
        forwarded.on('error', () => response.destroy());
        request.pipe(forwarded);
    });
    await new Promise((resolve) => proxy.listen(0, '127.0.0.1', resolve));
    return { proxy, address: `http://127.0.0.1:${proxy.address().port}/` };
}

/** Waits for the summary the page writes into its `#output` element, and prints everything. */
async function readResult(page) {
    const deadline = Date.now() + TIMEOUT;
    let shown = '';
    for (;;) {
        const text = await page.evaluate('document.getElementById("output")?.textContent ?? ""');
        // The page replaces its first message, and only appends after that.
        process.stdout.write(text.startsWith(shown) ? text.slice(shown.length) : text);
        shown = text;
        const result = text.match(/^test result: (\w+)\. (\d+) passed/m);
        if (result) {
            process.stdout.write('\n');
            // `run.mjs` adds these up, because a single file without a matching test is fine.
            const tally = process.env.RPIXI_TEST_TALLY;
            if (tally) appendFileSync(tally, `${result[2]}\n`);
            return result[1] === 'ok';
        }
        if (Date.now() > deadline) throw new Error(`no result after ${TIMEOUT / 1000} s`);
        await new Promise((resolve) => setTimeout(resolve, 100));
    }
}

async function main() {
    const { server, url } = startServer(`127.0.0.1:${await freePort()}`);
    let chrome, proxy;
    try {
        const target = await url;
        if (!target) return true;
        let address;
        ({ proxy, address } = await startProxy(target));
        chrome = await Chrome.launch();
        const page = await chrome.newPage();
        await page.expose('rpixiDriver_send', (text) => sendInput(page, text));
        await page.send('Page.addScriptToEvaluateOnNewDocument', {
            source: 'globalThis.rpixiDriver = { send: rpixiDriver_send };',
        });
        await page.open(address);
        return await readResult(page);
    } finally {
        await chrome?.close();
        proxy?.close();
        server.kill();
    }
}

main().then(
    (passed) => process.exit(passed ? 0 : 1),
    (error) => {
        console.error(error.message);
        process.exit(1);
    },
);
