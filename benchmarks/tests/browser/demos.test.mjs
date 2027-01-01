// Measures a demo with builds for debugging. Whether the times are right is not looked at, only that they are there.

import assert from 'node:assert/strict';
import { join } from 'node:path';
import { after, before, test } from 'node:test';

import { buildRpixi } from '../../../tests/demos/driver/build.mjs';
import { readManifest } from '../../../tests/demos/driver/inventory.mjs';
import { pageOf, rpixiPageOf } from '../../../tests/demos/driver/pages.mjs';
import { serve } from '../../../tests/demos/driver/server.mjs';
import { buildNative } from '../../driver/build.mjs';
import { Chrome } from '../../driver/chrome.mjs';
import { DemoBench } from '../../driver/demos.mjs';
import { GROUPS } from '../../driver/groups.mjs';
import { OUTPUT } from '../../driver/paths.mjs';

const ALL = Object.keys(GROUPS);
/** Moves all the time, and loads pictures. */
const DEMO = 'container_tinting';
/** Each copy draws into a texture of its own, and then that texture. */
const WITH_TEXTURE = 'rendering_render-texture_buffer';
const WEB = join(OUTPUT, 'demos-web-debug');

let bench;
let demo;
let withTexture;

before(async () => {
    await buildRpixi({ release: false, directory: WEB });
    const native = await buildNative({ isDebug: true });
    const manifest = await readManifest();
    [demo, withTexture] = [DEMO, WITH_TEXTURE].map((name) => manifest.demo.find(({ id }) => id === name));
    bench = await DemoBench.open({ manifest, headless: true, web: WEB, native });
});
after(() => bench?.close());

test('a demo is drawn in all groups, with the same draw calls for all of rpixi', async () => {
    const drawsOf = async (group, copies) => {
        const { counts, stats, scheduledGc } = await bench.run(group, { demo, copies, metric: 'draws', steps: [3, 6] });
        assert.equal(scheduledGc, false, group);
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

test('all groups draw as many copies as they are told to', async () => {
    for (const copies of [1, 4]) {
        for (const group of ALL) {
            const { counts, stats } = await bench.run(group, { demo: withTexture, copies, metric: 'draws', steps: [3, 4] });
            assert.equal(counts?.at(-1).all ?? stats.at(-1), 2 * copies, `${group}, ${copies} copies`);
        }
    }
});

test('the pages let other tasks run as often as page/demo.js takes into account', async () => {
    const source = `
        globalThis.turns = 0;
        // The page of PixiJS replaces this clock.
        globalThis.timer = setTimeout.bind(globalThis);
        const { postMessage } = MessagePort.prototype;
        MessagePort.prototype.postMessage = function (...args) {
            turns++;
            return postMessage.apply(this, args);
        };`;
    const count = `(async () => {
        while (!globalThis.demo) await new Promise((resolve) => timer(resolve, 5));
        await demo.ready;
        const seen = [];
        for (let step = 1; step <= 3; step++) {
            turns = 0;
            await demo.prepare(step);
            const prepared = turns;
            demo.frame();
            turns = 0;
            await demo.settled();
            seen.push([prepared, turns]);
        }
        return seen;
    })()`;
    const moves = [10, 20].map((x) => ({ step: 2, kind: 'move', x, y: 10 }));
    const job = { demo: { ...demo, input: moves }, backend: 'webgl2', measure: true };
    const server = await serve(await readManifest(), { rpixi: WEB });
    const chrome = await Chrome.launch({ headless: true });
    try {
        for (const [address, expected] of [
            [pageOf(job), [[0, 1], [2, 1], [0, 1]]],
            [rpixiPageOf(job), [[0, 0], [0, 0], [0, 0]]],
        ]) {
            const page = await chrome.openPage();
            await page.send('Page.addScriptToEvaluateOnNewDocument', { source });
            await page.open(server.url + address);
            assert.deepEqual(await page.evaluate(count), expected);
        }
    } finally {
        await chrome.close();
        await server.close();
    }
});

const framesOf = ({ cpuUs }) => cpuUs.reduce((sum, [, count]) => sum + count, 0);

test('the times of a demo are there', async () => {
    for (const group of ALL) {
        const result = await bench.run(group, { demo, copies: 4, metric: 'time', steps: [11, 40] });
        assert.equal(result.scheduledGc, false, group);
        const text = `${group}: ${JSON.stringify(result)}`;
        assert.deepEqual([result.frames, result.alone.frames], [15, 15], text);
        assert.equal(framesOf(result), 15);
        for (const loop of [result, result.alone]) assert.ok(loop.frameMs > 0 && loop.longestMs > 0, text);
        assert.ok(result.heldMs > 0 && result.waitedMs >= 0, text);
    }
    // With few steps, and with steps that do not count.
    for (const group of ['P-GL', 'R-N']) {
        const job = { demo, copies: 1, metric: 'time', steps: [11, 30] };
        const whole = await bench.run(group, { ...job, paces: ['alone'] });
        assert.deepEqual([whole.frames, framesOf(whole), whole.alone.frames], [undefined, 20, 20], group);
        const skipping = await bench.run(group, { ...job, paces: ['together', 'alone'], skip: 4 });
        assert.deepEqual([skipping.frames, skipping.alone.frames], [6, 6], group);
    }
});

test('what goes wrong in a demo is an error, and not a time', async () => {
    const broken = { ...demo, input: [{ step: 2, kind: 'set', target: '#nothing', value: '1' }] };
    for (const group of ALL) {
        const job = { demo: broken, copies: 1, metric: 'time', steps: [3, 4] };
        await assert.rejects(bench.run(group, job), undefined, group);
    }
});
