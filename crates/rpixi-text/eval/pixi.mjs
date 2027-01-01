// Lets PixiJS lay out random texts in Chrome for Testing and writes what it finds, for tests/pixi.rs to compare with.
//
//   node crates/rpixi-text/eval/pixi.mjs [file] [number of cases] [seed] [kinds]
//
// Kinds are separated by commas and add rarer things: emoji, marks, hebrew, sizes, spacing, narrow, baseline, tags, space.
//
// The default file is the one in the repository. To compare with others:
//
//   PIXI_CASES=/path/to/file cargo test -p rpixi-text --test pixi -- --nocapture
//
// PIXI overrides the build of PixiJS expected in reference/npm.

import { writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { crate, root, runInChrome, serve } from './chrome.mjs';

const pixi = resolve(process.env.PIXI ?? join(root, 'reference/npm/pixi.js/dist/pixi.min.mjs'));
const output = resolve(process.argv[2] ?? join(crate, 'tests/data/pixi.json'));
const [count, seed] = [process.argv[3] ?? 40, process.argv[4] ?? 1];

const server = await serve((name) => {
    if (name === 'pixi.mjs') return pixi;

    return join(crate, /\.[ot]tf$/.test(name) ? 'tests/fonts' : 'eval', name);
});
let result;

try {
    result = await runInChrome(`http://127.0.0.1:${server.address().port}/pixi.html?count=${count}&seed=${seed}&kinds=${process.argv[5] ?? ''}`);
} finally {
    server.close();
}

const { browser, version, ...groups } = result;
const lines = Object.entries(groups).map(([name, cases]) =>
    `"${name}":[\n${cases.map((entry) => JSON.stringify(entry)).join(',\n')}\n]`);

writeFileSync(output, `{"browser":"${browser}","pixi":"${version}",\n${lines.join(',\n')}\n}\n`);
console.log(browser, `PixiJS ${version}`, ...Object.entries(groups).map(([name, cases]) => `${name} ${cases.length}`));
