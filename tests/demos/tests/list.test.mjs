// Checks demos.toml, and that the checks find mistakes in it. Needs the directory `reference`.

import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';

import { referenceOf } from '../driver/compare.mjs';
import { recordCopies } from '../driver/copies.mjs';
import { MANIFEST, RPIXI_CELLS, checkManifest, readManifest, upstreamDemos } from '../driver/inventory.mjs';
import { parseToml } from '../driver/toml.mjs';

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
    assert.match(await problemsAfter((demo) => delete demo.not_applicable, isAgreed), /not_applicable has to give the reason/);
    assert.match(
        await problemsAfter((demo) => delete demo.adapted, ({ r_gpu }) => r_gpu === 'adapted'),
        /adapted has to give the reason/,
    );
});

const isAgreed = ({ id }) => id === 'dom-container_html_text-area';

test('no cell is left out without the consent of the user', async () => {
    const { demo: demos } = await readManifest();
    const leftOut = demos.flatMap((demo) => RPIXI_CELLS.filter((cell) => demo[cell] === 'n/a').map((cell) => [demo.id, cell]));
    assert.deepEqual(leftOut, [['dom-container_html_text-area', 'r_n'], ['html-source_interactive_form', 'r_n']]);
    const leaveOut = (cell) => (demo) => Object.assign(demo, { [cell]: 'n/a', not_applicable: 'The user agreed.' });
    for (const cell of RPIXI_CELLS) assert.match(await problemsAfter(leaveOut(cell)), new RegExp(`${cell} is n/a without the consent`));
    // The consent is for the desktop only.
    assert.match(await problemsAfter(leaveOut('r_gpu'), isAgreed), /r_gpu is n\/a without the consent/);
    assert.equal(await problemsAfter(leaveOut('r_n'), isAgreed), '');
});

test('rpixi is compared with the backend of PixiJS that draws right', async () => {
    const { demo: demos } = await readManifest();
    const pairsOf = (demo) => RPIXI_CELLS.map((cell) => referenceOf(demo, cell)).join(' ');
    const { 'p_gpu p_gl p_gpu': usual, 'p_gl p_gl p_gl': onlyWebGl, ...others } = Object.groupBy(demos, pairsOf);
    assert.deepEqual([usual.length, onlyWebGl.length, others], [115 - 8 - 16, 8 + 16, {}]);
    for (const demo of onlyWebGl) assert.ok(demo.p_gpu === 'unsupported' || demo.narrow_shadow, demo.id);
});

test('numbers of copies that PixiJS does not finish are found', async () => {
    const failed = { copies: 16, cell: 'p_gpu', reason: 'out of memory' };
    const withCopies = (copies, entry = failed) => problemsAfter((demo) => Object.assign(demo, { copies, copies_failed: [entry] }));
    assert.equal(await withCopies(4), '');
    assert.match(await withCopies(16), /copies is 16, but p_gpu fails with 16/);
    assert.match(await withCopies(64), /copies is 64, but p_gpu fails with 16/);
    assert.match(await withCopies(5), /copies has to be one of 1, 4, 16, 64, 256/);
    assert.match(await withCopies(4, { ...failed, reason: '' }), /copies_failed needs/);
    assert.match(await withCopies(4, { ...failed, cell: 'r_gpu' }), /copies_failed needs/);
});

test('recording the copies changes nothing else in the list', async () => {
    const text = await readFile(MANIFEST, 'utf8');
    const failed = [{ copies: 64, cell: 'p_gpu', reason: 'a "quoted" reason' }];
    for (const { id } of parseToml(text).demo) {
        const bare = recordCopies(text, id, { failed: [] });
        const recorded = recordCopies(bare, id, { copies: 16, failed });
        const expected = parseToml(bare);
        Object.assign(expected.demo.find((demo) => demo.id === id), { copies: 16, copies_failed: failed });
        assert.deepEqual(parseToml(recorded), expected);
        assert.equal(recordCopies(recorded, id, { failed: [] }), bare);
    }
    assert.throws(() => recordCopies(text, 'invented', { failed }), /there is no demo invented/);
});

test('entries that do not fit the source of the demo are found', async () => {
    assert.match(await problemsAfter((demo) => (demo.packages = ['three'])), /packages have to be: none/);
    assert.match(await problemsAfter((demo) => delete demo.patched, ({ patched }) => patched), /patched has to be true/);
    assert.match(await problemsAfter((demo) => (demo.patched = true), ({ patched }) => !patched), /patched has to be false/);
    const isNarrow = ({ narrow_shadow }) => narrow_shadow;
    assert.match(await problemsAfter((demo) => delete demo.narrow_shadow, isNarrow), /narrow_shadow has to be true/);
    assert.match(await problemsAfter((demo) => (demo.narrow_shadow = true)), /narrow_shadow has to be false/);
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
