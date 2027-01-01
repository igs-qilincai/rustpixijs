import assert from 'node:assert/strict';
import { test } from 'node:test';
import { play } from '../scenes/spine/players.js';

class Track {
    state = { setAnimation: (...args) => { this.track = args; } };
    pivot = { set: (...xy) => { this.origin = xy; } };
    position = { set: (...xy) => { this.at = xy; } };
    scale = { set: (s) => { this.zoom = s; } };
    time = 0;
    constructor(options) { Object.assign(this, options); }
    update(dt) { this.time += dt; }
}

test('Spine players share data, fill a grid and advance by a fixed step without a ticker', () => {
    const skeleton = {};
    const bounds = { x: 10, y: -10, width: 200, height: 100 };
    for (const [n, columns, rows] of [[10, 5, 2], [50, 10, 5], [200, 19, 11]]) {
        const players = [];
        const stage = { addChild: (node) => players.push(node) };
        const frame = play(Track, stage, skeleton, 'walk', bounds, n);
        assert.equal(players.length, n);
        const [w, h] = [1280 / columns, 720 / rows];
        for (const [i, player] of players.entries()) {
            assert.equal(player.skeletonData, skeleton);
            assert.equal(player.autoUpdate, false);
            assert.deepEqual(player.track, [0, 'walk', true]);
            assert.equal(player.time, i / 512);
            assert.deepEqual(player.origin, [110, 40]);
            assert.deepEqual(player.at, [((i % columns) + 0.5) * w, (Math.floor(i / columns) + 0.5) * h]);
            assert.equal(player.zoom, 0.7 * Math.min(w / bounds.width, h / bounds.height));
        }
        for (let step = 1; step <= 30; step++) frame(step);
        for (const [i, player] of players.entries()) assert.equal(player.time, i / 512 + 30 * 65 / 4096);
    }
});
