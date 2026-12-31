// Checks demos.toml, and that the checks find mistakes in it. Needs the directory `reference`.

import assert from 'node:assert/strict';
import { test } from 'node:test';

import { checkManifest, readManifest, upstreamDemos } from '../driver/inventory.mjs';

/** Problems after a change to the first demo that `matches`. */
async function problemsAfter(change, matches = () => true) {
    const manifest = await readManifest();
    change(manifest.demo.find(matches), manifest);
    return (await checkManifest(manifest)).join('\n');
}

test('the list has exactly the demos of upstream', async () => {
    const { demo } = await readManifest();
    const count = (origin) => upstreamDemos().filter((upstream) => upstream.origin === origin).length;
    assert.deepEqual(['examples', 'docs', 'site'].map(count), [103, 4, 8]);
    assert.deepEqual(demo.map(({ id }) => id).sort(), upstreamDemos().map(({ id }) => id).sort());
    assert.deepEqual(await checkManifest(await readManifest()), []);
});

test('a missing, unknown or repeated demo is found', async () => {
    assert.match(await problemsAfter((demo, { demo: all }) => all.splice(all.indexOf(demo), 1)), /is missing in demos\.toml/);
    assert.match(await problemsAfter((demo, { demo: all }) => all.push(demo)), /is listed twice/);
    assert.match(await problemsAfter((demo) => (demo.id = 'invented')), /invented: does not exist upstream/);
});

test('a cell without a state or a reason is found', async () => {
    assert.match(await problemsAfter((demo) => delete demo.r_gl), /r_gl is missing/);
    assert.match(await problemsAfter((demo) => (demo.p_gpu = 'skipped')), /p_gpu is neither run nor unsupported/);
    assert.match(await problemsAfter((demo) => (demo.p_gpu = 'unsupported')), /unsupported has to give the reason/);
    assert.match(await problemsAfter((demo) => (demo.r_n = 'n/a')), /not_applicable has to give the reason/);
    assert.match(
        await problemsAfter((demo) => delete demo.adapted, ({ r_gpu }) => r_gpu === 'adapted'),
        /adapted has to give the reason/,
    );
});

test('entries that do not fit the source of the demo are found', async () => {
    assert.match(await problemsAfter((demo) => (demo.packages = ['three'])), /packages have to be: none/);
    assert.match(await problemsAfter((demo) => delete demo.patched, ({ patched }) => patched), /patched has to be true/);
    assert.match(await problemsAfter((demo) => (demo.patched = true), ({ patched }) => !patched), /patched has to be false/);
    assert.match(await problemsAfter((demo) => demo.assets.push('pixijs/none.png')), /none\.png does not exist/);
    const unlicensed = await problemsAfter((demo, manifest) => (manifest.license = []), ({ assets }) => assets.length > 0);
    assert.match(unlicensed, /is in no \[\[license\]\] table/);
});

test('steps that prove nothing are found', async () => {
    assert.match(await problemsAfter((demo) => (demo.shots = [1]), ({ kind }) => kind === 'animated'), /at least three shots/);
    assert.match(
        await problemsAfter((demo) => demo.input.push({ step: 9999, kind: 'tap', x: 0, y: 0 }), ({ input }) => input.length > 0),
        /no shot shows the input of step 9999/,
    );
});

test('a patch that does not fit the file is found', async () => {
    assert.match(await problemsAfter((_, { patch }) => (patch[0].replace[1].count = 5)), /contains "dust\.u" 6 times instead of 5/);
    assert.match(await problemsAfter((_, { patch }) => (patch[0].replace[0].from = 'gone')), /contains "gone" 0 times/);
});
