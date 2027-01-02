// Draws every scene once with its smallest number of objects, with builds for debugging. No times are looked at.

import assert from 'node:assert/strict';
import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, before, test } from 'node:test';

import { buildNative, buildWeb, webDirectory } from '../../driver/build.mjs';
import { casesOf, readScenes, writtenScenes } from '../../driver/cases.mjs';
import { GROUPS } from '../../driver/groups.mjs';
import { Bench } from '../../driver/measure.mjs';
import { serve } from '../../driver/server.mjs';
import { SMOKE, Session } from '../../driver/session.mjs';
import { Store } from '../../driver/store.mjs';

const ALL = Object.keys(GROUPS);
const OPTIONS = { ...SMOKE, headless: true };
/**
 * What the README of each scene says, for its smallest number. A draw call has room for 16 textures. Two numbers are
 * those of PixiJS and of rpixi.
 */
const KNOWN_DRAWS = {
    'sprites/moving': 1,
    'sprites/static': 1,
    'textures/moving': 63,
    'textures/static': 63,
    'blending/moving': 1000,
    'blending/static': 1000,
    // The background, and for each one its picture, the blending, and the sprite after it.
    'blending/advanced': 31,
    'filters/color': 2,
    'filters/blur': 9,
    'filters/stacked': 12,
    // A stencil mask draws the shape twice. rpixi clips rectangles with a scissor.
    'masks/rectangle': [30, 10],
    'masks/circle': 30,
    'masks/sprite': 20,
    'bitmap-text/static': 1,
    'bitmap-text/changed': 1,
    // PixiJS has a texture for each.
    'text/static': [7, 1],
    'text/changed': 1,
    'mesh/one-shader': 100,
    'mesh/materials': 100,
};
/** WebGPU passes on the last frame, once the target has any stencil buffer it needs. */
const KNOWN_PASSES = {
    'blending/advanced': [21, 30],
    'filters/stacked': [11, 11],
    'masks/rectangle': [1, 1],
    'masks/circle': [1, 1],
    'masks/sprite': [21, 21],
};

const scenes = readScenes();
/** The smallest number of each variant, and never more than what takes seconds without optimizations. */
const cases = casesOf(scenes, writtenScenes(scenes))
    .filter((one, i, all) => all.findIndex((other) => other.scene === one.scene && other.variant === one.variant) === i)
    .map((one) => ({ ...one, count: Math.min(one.count, 1000) }));

let server;
let bench;
let directory;

before(async () => {
    await buildWeb({ directory: webDirectory(true), isDebug: true });
    const native = await buildNative({ isDebug: true });
    server = await serve(webDirectory(true));
    bench = new Bench({ server, native, headless: true });
    directory = await mkdtemp(join(tmpdir(), 'rpixi-benchmark-test-'));
});
after(async () => {
    await bench?.close();
    await server?.close();
    if (directory) await rm(directory, { recursive: true });
});

async function measure(chosen, groups, metrics, { as = bench, name }) {
    const store = new Store(join(directory, `${name}.jsonl`));
    const watcher = { conditions: async () => ({}), quiet: async () => {}, since: async () => undefined };
    const session = new Session({ bench: as, store, watcher, options: OPTIONS, isStrict: false, log: () => {} });
    session.fingerprintOf = async () => 'debug';
    await session.scenes(chosen, groups, metrics);
    return { session, store };
}

for (const one of cases) {
    test(`${one.id} looks the same in all groups, with the draw calls that rpixi counts`, async () => {
        const name = one.id.replaceAll('/', '-');
        const { session, store } = await measure([one], ALL, ['draws'], { name });
        assert.deepEqual(session.failures, []);
        const draws = store.runs.filter(({ metric }) => metric === 'draws');
        assert.equal(draws.length, ALL.length);
        const known = [KNOWN_DRAWS[`${one.scene}/${one.variant}`] ?? []].flat();
        for (const { group, result } of draws) {
            assert.equal(result.scheduledGc, false, group);
            const counts = result.counts?.map(({ all }) => all) ?? result.stats;
            assert.ok(counts.length > 0 && counts.every((count) => count > 0), group);
            const every = group.startsWith('P-') ? known[0] : known.at(-1);
            if (every) assert.deepEqual(counts, counts.map(() => every), group);
            assert.ok(result.texturesPerBatch > 0, group);
            assert.equal(result.messages, undefined, `${group} has logged ${result.messages}`);
        }
        const [ofPixi, ofRpixi] = ['P-GPU', 'R-GPU'].map(
            (group) => draws.find((run) => run.group === group).result.counts.at(-1).passes,
        );
        assert.deepEqual([ofPixi, ofRpixi], KNOWN_PASSES[`${one.scene}/${one.variant}`] ?? [ofPixi, ofPixi]);
        const isCounted = (group) => draws.find((run) => run.group === group).result.counts.every(({ stats }) => stats > 0);
        assert.ok(isCounted('R-GPU') && isCounted('R-GL'));
    });
}

test('times of the GPU and memory are there', async () => {
    const chosen = cases.filter(({ id }) => id.startsWith('sprites/moving/'));
    const { session, store } = await measure(chosen, ALL, ['gpu', 'memory'], { name: 'others' });
    assert.deepEqual(session.failures, []);
    const gpu = store.runs.filter(({ metric }) => metric === 'gpu');
    assert.deepEqual(gpu.map(({ group }) => group).sort(), ['P-GPU', 'R-GPU', 'R-N']);
    for (const { result } of gpu) {
        assert.equal(result.scheduledGc, false);
        assert.equal(result.gpuUs.reduce((sum, [, count]) => sum + count, 0), OPTIONS.frames);
        assert.ok(result.gpuUs.some(([time]) => time > 0));
        assert.equal(result.passes, 1);
    }
    const memory = store.runs.filter(({ metric }) => metric === 'memory');
    assert.equal(memory.length, ALL.length);
    for (const { result } of memory) {
        assert.equal(result.scheduledGc, false);
        assert.ok(Object.values(result.processes).every((bytes) => bytes > 1024 ** 2), JSON.stringify(result));
    }
});

test('the time of a scene is there, and what the processes of Chrome use', async () => {
    const chosen = cases.filter(({ id }) => id.startsWith('sprites/moving/'));
    const { session, store } = await measure(chosen, ALL, ['time'], { name: 'time' });
    assert.deepEqual(session.failures, []);
    const runs = store.runs.filter(({ metric }) => metric === 'time');
    assert.deepEqual(runs.map(({ group }) => group).sort(), ALL.toSorted());
    for (const { group, result } of runs) {
        assert.equal(result.scheduledGc, false, group);
        const text = `${group}: ${JSON.stringify(result)}`;
        assert.ok(result.frameMs > 0 && result.alone.frameMs > 0 && result.frames >= OPTIONS.frames, text);
        if (group === 'R-N') assert.equal(result.used, undefined);
        else assert.ok(result.used.page > 0 && result.used.gpu > 0 && result.used.frames >= OPTIONS.processes.frames, text);
    }
});

test('a side that draws something else is refused', async () => {
    const chosen = cases.filter(({ id }) => id.startsWith('sprites/static/'));
    // 50 sprites less than the other groups.
    const wrong = {
        run: (group, job) => bench.run(group, group === 'R-GL' ? { ...job, count: job.count - 50 } : job),
        close: () => bench.close(),
    };
    const { session, store } = await measure(chosen, ['P-GL', 'R-GL', 'R-GPU', 'P-GPU'], ['time'], { as: wrong, name: 'wrong' });
    assert.deepEqual(session.failures.map(({ group, metric }) => [group, metric]), [['R-GL', 'picture']]);
    assert.match(session.failures[0].problem, /pixels differ/);
    const timed = store.runs.filter(({ metric }) => metric === 'time').map(({ group }) => group);
    assert.deepEqual(timed.sort(), ['P-GL', 'P-GPU', 'R-GPU']);
});
