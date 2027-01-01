// Fetches the official Spine runtime for PixiJS into the ignored directory `reference/npm`, next to the PixiJS package
// that `scripts/fetch-reference.sh npm` puts there. Versions and hashes are in tests/demos/reference.lock.
//
// usage: node crates/rpixi-spine/compare/fetch.mjs

import { createHash } from 'node:crypto';
import { existsSync } from 'node:fs';
import { mkdir, mkdtemp, readFile, rename, rm, writeFile } from 'node:fs/promises';
import { dirname, join } from 'node:path';

import { ROOT, UPSTREAM, runOrThrow } from '../../../tests/visual/driver/tools.mjs';

const NPM = join(UPSTREAM, '../npm');
const REGISTRY = 'https://registry.npmjs.org';

const lock = await readFile(join(ROOT, 'tests/demos/reference.lock'), 'utf8');
const packages = [...lock.matchAll(/^spine (\S+) (\S+) (\S+)$/gm)];
if (packages.length === 0) throw new Error('the lock file lists no Spine packages');
await mkdir(join(NPM, 'archives'), { recursive: true });
for (const [, integrity, version, name] of packages) {
    const archive = join(NPM, 'archives', `${name.replace('@', '').replace('/', '-')}-${version}.tgz`);
    const isThere = existsSync(archive);
    const content = isThere ? await readFile(archive) : await download(name, version);
    const hash = `sha512-${createHash('sha512').update(content).digest('base64')}`;
    if (hash !== integrity) throw new Error(`${name} ${version} has the hash ${hash} instead of ${integrity}`);
    if (!isThere) await writeFile(archive, content);
    // Unpacked again each time, so that the files are those of the archive.
    const fresh = await mkdtemp(join(NPM, '.fetch-'));
    const target = join(NPM, name);
    try {
        await runOrThrow('tar', ['-xzf', archive, '-C', fresh, '--strip-components', '1']);
        await rm(target, { recursive: true, force: true });
        await mkdir(dirname(target), { recursive: true });
        await rename(fresh, target);
    } finally {
        await rm(fresh, { recursive: true, force: true });
    }
    console.log(`${name} ${version} is in place.`);
}

async function download(name, version) {
    const url = `${REGISTRY}/${name}/-/${name.split('/').pop()}-${version}.tgz`;
    const response = await fetch(url);
    if (!response.ok) throw new Error(`${url}: ${response.status} ${response.statusText}`);
    return Buffer.from(await response.arrayBuffer());
}
