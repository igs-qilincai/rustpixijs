// Measures a demo with builds for debugging. Whether the times are right is not looked at, only that they are there.

import assert from 'node:assert/strict';
import { join } from 'node:path';
import { after, before, test } from 'node:test';

import { buildRpixi } from '../../../tests/demos/driver/build.mjs';
import { readManifest } from '../../../tests/demos/driver/inventory.mjs';
import { buildNative } from '../../driver/build.mjs';
import { DemoBench } from '../../driver/demos.mjs';
import { GROUPS } from '../../driver/groups.mjs';
import { OUTPUT } from '../../driver/paths.mjs';

const ALL = Object.keys(GROUPS);
/** Moves all the time, and loads pictures. */
const DEMO = 'container_tinting';

let bench;
let demo;

before(async () => {
    const web = join(OUTPUT, 'demos-web-debug');
    await buildRpixi({ release: false, directory: web });
    const native = await buildNative({ isDebug: true });
    const manifest = await readManifest();
    demo = manifest.demo.find(({ id }) => id === DEMO);
    bench = await DemoBench.open({ manifest, headless: true, web, native });
});
after(() => bench?.close());

test('a demo is drawn in all groups, with the same draw calls for all of rpixi', async () => {
    const drawsOf = async (group, copies) => {
        const { counts, stats } = await bench.run(group, { demo, copies, metric: 'draws', steps: [3, 6] });
        const list = counts?.map(({ all }) => all) ?? stats;
        assert.equal(list.length, 4);
        assert.ok(list.every((count) => count > 0), `${group}: ${list}`);
        return list.at(-1);
    };
    for (const copies of [1, 4]) {
        const ours = [];
        for (const group of ['R-GPU', 'R-GL', 'R-N']) ours.push(await drawsOf(group, copies));
        assert.ok(ours.every((count) => count === ours[0]), `${copies} copies: ${ours}`);
        for (const group of ['P-GPU', 'P-GL']) await drawsOf(group, copies);
    }
});

test('the times of a demo are there', async () => {
    for (const group of ALL) {
        const result = await bench.run(group, { demo, copies: 4, metric: 'time', steps: [11, 40] });
        const text = `${group}: ${JSON.stringify(result)}`;
        assert.equal(result.frames, 30);
        assert.equal(result.cpuUs.reduce((sum, [, count]) => sum + count, 0), 30);
        assert.ok(result.frameMs > 0 && result.waitedMs >= 0 && result.longestMs > 0, text);
    }
});

test('what goes wrong in a demo is an error, and not a time', async () => {
    const broken = { ...demo, input: [{ step: 2, kind: 'set', target: '#nothing', value: '1' }] };
    for (const group of ALL) {
        const job = { demo: broken, copies: 1, metric: 'time', steps: [3, 4] };
        await assert.rejects(bench.run(group, job), undefined, group);
    }
});
