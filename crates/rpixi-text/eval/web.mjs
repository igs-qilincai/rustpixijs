// Builds the web evaluation, runs it in Chrome for Testing and compares it with the native build.
//
//   node crates/rpixi-text/eval/web.mjs [output directory]
//
// Writes the reports and comparison.png, with rpixi on the left and Chrome on the right.
// CHROME and WASM_BINDGEN override the tools expected in .tools. EXTRA_FONT names a font to time as well.

import { execFileSync } from 'node:child_process';
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { crate, root, runInChrome, serve } from './chrome.mjs';

const output = resolve(process.argv[2] ?? join(root, 'target/text-eval'));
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

mkdirSync(output, { recursive: true });
build();
const server = await serve((name) => {
    if (name === 'extra-font') return resolve(process.env.EXTRA_FONT ?? '');
    const directory = /\.([ot]tf|txt)$/.test(name) ? 'tests/fonts' : name.startsWith('page.') && 'eval';

    return directory ? join(crate, directory, name) : join(output, 'www', name);
});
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
