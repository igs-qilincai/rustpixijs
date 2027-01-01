// Runs the spike on every backend and reports what it measures.
//
//   node examples/spike/harness/run.mjs [render] [fallback] [probe] [size] [bench] [compare]
//
// Without arguments everything runs, which takes a while: size makes fifteen optimized builds. Results
// go to target/spike/results. Set RPIXI_TOOLS or CHROME if the tools are not in .tools. Runs in headed
// Chrome need an unlocked screen and hang without it. HEADLESS_ONLY=1 leaves them out. compare needs PixiJS from
// scripts/fetch-reference.sh and waits until other programs are quiet, see compare.mjs.
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

import { bench } from './bench.mjs';
import { OUTPUT, buildDesktop, buildWeb } from './build.mjs';
import { compare } from './compare.mjs';
import { fallback } from './fallback.mjs';
import { probe } from './probe.mjs';
import { render } from './render.mjs';
import { size } from './size.mjs';

const COMMANDS = { render, fallback, probe, size, bench, compare };

const names = process.argv.length > 2 ? process.argv.slice(2) : Object.keys(COMMANDS);
const unknown = names.filter((name) => !Object.hasOwn(COMMANDS, name));
if (unknown.length > 0) {
    console.error(`unknown command: ${unknown.join(', ')}`);
    process.exit(2);
}

const results = join(OUTPUT, 'results');
await mkdir(results, { recursive: true });
await buildDesktop();
const { id: build } = await buildWeb('both');

let failed = false;
for (const name of names) {
    console.log(`\n== ${name}`);
    const { data, failures } = await COMMANDS[name](build, results);
    await writeFile(join(results, `${name}.json`), `${JSON.stringify(data, null, 2)}\n`);
    for (const failure of failures) console.log(`FAILED: ${failure}`);
    failed ||= failures.length > 0;
}
process.exitCode = failed ? 1 : 0;
