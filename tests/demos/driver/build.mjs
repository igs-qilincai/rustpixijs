// Builds examples/demos for the browser.

import { cp, readFile, rm, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';

import { ROOT, buildWeb } from '../../visual/driver/tools.mjs';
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
