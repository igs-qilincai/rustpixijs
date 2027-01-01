// Builds examples/demos for the browser, and runs it on the desktop.

import { cp, readFile, rm, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

import { ROOT, buildWeb, run } from '../../visual/driver/tools.mjs';
import { RPIXI } from './server.mjs';

/** Resolves with the ids of the demos in the build, which are also in `ported.json`. */
export async function buildRpixi({ release, directory = RPIXI }) {
    await rm(directory, { recursive: true, force: true });
    await buildWeb({ crate: 'demos', bin: 'demos', release, directory });
    await cp(join(ROOT, 'examples/demos/web'), directory, { recursive: true });
    const { initSync, ported } = await import(pathToFileURL(join(directory, 'demos.js')));
    initSync({ module: await readFile(join(directory, 'demos_bg.wasm')) });
    const ids = ported();
    await writeFile(join(directory, 'ported.json'), JSON.stringify(ids));
    return ids;
}

/** Builds the program for the desktop if something has changed, and runs it. */
export function runDesktop(args, { release, capture }) {
    const profile = release ? ['--release'] : [];
    return run('cargo', ['run', '--quiet', '-p', 'demos', ...profile, '--', ...args], { capture });
}

/** What `result.json` of the desktop has to name. */
export async function desktopBuild({ release }) {
    const { code, output } = await runDesktop(['--build'], { release, capture: true });
    if (code !== 0) throw new Error('the program for the desktop cannot be built');
    return output.trim();
}
