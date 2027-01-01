import assert from 'node:assert/strict';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';

import { checkBuild, featuresFor } from '../driver/build.mjs';
import { casesOf, readScenes, writtenScenes } from '../driver/cases.mjs';
import { HERE } from '../driver/paths.mjs';

const scenes = readScenes();

test('every directory has what it needs', () => {
    const list = readFileSync(join(HERE, 'src/scenes.rs'), 'utf8');
    for (const { name, title, measures, missing, variants } of readScenes({ spine: true })) {
        const has = (file) => existsSync(join(HERE, 'scenes', name, file));
        assert.ok(title && measures, `${name}: scene.json says too little`);
        assert.ok(has('README.md'), `${name}: README.md is missing`);
        assert.ok(has('rpixi.rs'), `${name}: rpixi.rs is missing`);
        assert.equal(has('pixi.js'), !missing, `${name}: pixi.js`);
        assert.equal(Boolean(variants), !missing, `${name}: variants`);
        assert.ok(list.includes(`("${name}", `), `${name} is missing in src/scenes.rs`);
    }
});

test('the Spine feature selects the same scenes on both sides and invalidates an incompatible build', () => {
    const spine = process.env.RPIXI_BENCH_SPINE === '1';
    assert.equal(writtenScenes(scenes).includes('spine'), spine);
    assert.deepEqual(featuresFor('benchmarks'), spine ? ['--features', 'spine'] : []);
    assert.deepEqual(featuresFor('demos'), []);
    assert.deepEqual(checkBuild({ spine }), { spine });
    assert.throws(() => checkBuild({ spine: !spine }), /RPIXI_BENCH_SPINE/);
    if (spine) assert.throws(() => checkBuild({}), /RPIXI_BENCH_SPINE/);
    else assert.deepEqual(checkBuild({}), {});
    assert.throws(() => casesOf(readScenes({ spine: false }), ['spine']), /no written scene/);
    const chosen = casesOf(readScenes({ spine: true }), ['spine']);
    assert.deepEqual(chosen.map(({ id }) => id), ['spine/walk/10', 'spine/walk/50', 'spine/walk/200']);
    for (const one of chosen) {
        assert.deepEqual(one.params, { animation: 'walk' });
        assert.deepEqual(Object.keys(one.files).sort(), ['atlas', 'image', 'skeleton']);
        for (const path of Object.values(one.files)) assert.match(path, /^reference\/spine-examples\//);
    }
});

test('a case is chosen by its name or the beginning of it', () => {
    const ids = (only) => casesOf(scenes, only).map(({ id }) => id);
    assert.deepEqual(ids(['sprites/moving/1000']), ['sprites/moving/1000']);
    assert.ok(ids(['sprites/moving']).every((id) => id.startsWith('sprites/moving/')));
    assert.ok(ids(['tree', 'graphics']).some((id) => id.startsWith('graphics/')));
    assert.throws(() => ids(['sprites/mov']), /no written scene/);
});

test('calibration is only measured if it is asked for', () => {
    assert.ok(casesOf(scenes).every(({ scene }) => scene !== 'fill'));
    assert.ok(casesOf(scenes, ['fill']).length > 0);
});
