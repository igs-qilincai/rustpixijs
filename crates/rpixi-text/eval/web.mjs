// Builds the web evaluation, runs it in Chrome for Testing and compares it with the native build.
//
//   node crates/rpixi-text/eval/web.mjs [output directory]
//
// Writes the reports and comparison.png, with rpixi on the left and Chrome on the right.
// CHROME and WASM_BINDGEN override the tools expected in .tools. EXTRA_FONT names a font to time as well.

import { execFileSync, spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const crate = fileURLToPath(new URL('..', import.meta.url));
const root = resolve(crate, '../..');
const output = resolve(process.argv[2] ?? join(root, 'target/text-eval'));
const chrome = process.env.CHROME ?? join(root, '.tools/chrome-for-testing/chrome-mac-arm64',
    'Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing');
const wasmBindgen = process.env.WASM_BINDGEN ?? join(root, '.tools/bin/wasm-bindgen');
const target = join(root, process.env.CARGO_TARGET_DIR ?? 'target');

const run = (command, args) =>
    execFileSync(command, args, { cwd: root, encoding: 'utf8', maxBuffer: 1 << 28, stdio: ['ignore', 'pipe', 'inherit'] });

function build() {
    const cargo = ['--locked', '--release', '-p', 'rpixi-text', '--example'];

    run('cargo', ['build', ...cargo, 'text_eval']);
    run('cargo', ['build', '--target', 'wasm32-unknown-unknown', ...cargo, 'text_eval_web']);
    run(wasmBindgen, ['--target', 'web', '--out-dir', join(output, 'www'),
        join(target, 'wasm32-unknown-unknown/release/examples/text_eval_web.wasm')]);
}

/** Serves the build output, the page and the test fonts. */
async function serve() {
    const types = { html: 'text/html', js: 'text/javascript', wasm: 'application/wasm' };
    const server = createServer((request, response) => {
        const name = new URL(request.url, 'http://localhost').pathname.slice(1);
        const directory = /\.([ot]tf|txt)$/.test(name) ? join(crate, 'tests/fonts')
            : name.startsWith('page.') ? join(crate, 'eval') : join(output, 'www');
        const path = name === 'extra-font' ? resolve(process.env.EXTRA_FONT ?? '')
            : join(directory, name.replaceAll('/', ''));

        try {
            const body = readFileSync(path);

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

async function runInChrome(url) {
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

        // The script may not have run yet when the target is attached.
        do {
            result = await client.send('Runtime.evaluate', {
                expression: 'globalThis.evaluation ?? new Promise((r) => setTimeout(r, 100))',
                awaitPromise: true, returnByValue: true,
            }, sessionId);
        } while (!result.exceptionDetails && result.result.value === undefined);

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

mkdirSync(output, { recursive: true });
build();
const server = await serve();
let web;

try {
    web = await runInChrome(`http://127.0.0.1:${server.address().port}/page.html`);
} finally {
    server.close();
}

const evaluate = join(target, 'release/examples/text_eval');
const native = run(evaluate, ['report']);

writeFileSync(join(output, 'native.txt'), native);
writeFileSync(join(output, 'web.txt'), web.report);
writeFileSync(join(output, 'comparison.png'), Buffer.from(web.picture.split(',')[1], 'base64'));
writeFileSync(join(output, 'web.json'), JSON.stringify({ ...web, report: undefined, picture: undefined }, null, 1));

/** Largest difference between two stroke images, which may also differ in size by a pixel. */
function strokeDifference(first, second) {
    const parse = (line) => {
        const [, , , left, top, size, data] = line.trim().split(' ');
        const [width, height] = size.split('x').map(Number);
        const pixels = Buffer.from(data, 'hex');

        return (x, y) => {
            const [column, row] = [x - left, y - top];

            return column >= 0 && row >= 0 && column < width && row < height ? pixels[(row * width) + column] : 0;
        };
    };
    const [a, b] = [parse(first), parse(second)];
    let largest = 0;

    for (let y = -300; y < 300; y++) {
        for (let x = -300; x < 300; x++) largest = Math.max(largest, Math.abs(a(x, y) - b(x, y)));
    }

    return largest;
}

/** Everything must be identical, except that pixels at the joins of strokes may be off a little. */
function compareReports(first, second) {
    const [a, b] = [first.split('\n'), second.split('\n')];
    let [others, strokes, largest] = [Math.abs(a.length - b.length), 0, 0];

    for (let i = 0; i < Math.min(a.length, b.length); i++) {
        if (a[i] === b[i]) continue;
        if (a[i].startsWith('  stroke') && b[i].startsWith('  stroke')) {
            strokes++;
            largest = Math.max(largest, strokeDifference(a[i], b[i]));
        } else others++;
    }
    const count = a.filter((line) => line.startsWith('  stroke')).length;

    console.log(`layout and fills: ${others} lines differ`);
    console.log(`strokes: ${strokes} of ${count} images differ, by at most ${largest}/255`);

    return others === 0 && largest <= 32;
}

console.log(web.browser);
console.log(native.trim().split('\n').pop());
const matches = compareReports(native, web.report);

const fonts = [join(crate, 'tests/fonts/RpixiTestTC.otf'), ...(process.env.EXTRA_FONT ? [resolve(process.env.EXTRA_FONT)] : [])];
const bench = run(evaluate, ['bench']) + fonts.map((font) => run(evaluate, ['bench-font', font])).join('');

console.log(`\nnative timings\n${bench}\nweb timings\n${web.bench}`);
console.log(web.summary);
process.exitCode = matches ? 0 : 1;
