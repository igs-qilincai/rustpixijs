import assert from 'node:assert/strict';
import { test } from 'node:test';
import { casesOf, readScenes } from '../driver/cases.mjs';
import { create } from '../scenes/tiling/pixi.js';

class Tile {
    position = { set: (x, y) => { this.at = [x, y]; } };
    tilePosition = { set: (x, y) => { this.offset = [x, y]; } };
    offset = [0, 0];
    constructor(options) { Object.assign(this, options); }
}

test('tiling alternates whole textures and atlas frames and scrolls only the pattern', () => {
    const cases = casesOf(readScenes(), ['tiling']);
    assert.deepEqual(cases.map((c) => c.count).sort((a, b) => a - b), [10, 10, 100, 100, 1000, 1000]);
    const build = (variant) => {
        const PIXI = {
            TilingSprite: Tile, Rectangle: class {}, BufferImageSource: class {},
            Texture: class { constructor(options) { Object.assign(this, options); } },
        };
        const tiles = [];
        const stage = { addChild: (tile) => tiles.push(tile) };
        const step = create({ PIXI, stage }, cases.find((c) => c.count === 10 && c.variant === variant));
        assert.equal(tiles.length, 10);
        for (const [i, tile] of tiles.entries()) {
            assert.equal(Boolean(tile.texture.frame), i % 2 === 1);
            assert.equal(tile.texture, tiles[i % 2].texture);
            assert.deepEqual([tile.width, tile.height], [200, 100]);
        }
        return { tiles, step };
    };
    const fixed = build('static');
    const moving = build('scrolling');
    const start = fixed.tiles.map((t) => [...t.at]);
    for (let i = 0; i <= 16; i++) {
        fixed.step(i);
        moving.step(i);
        for (const [j, tile] of moving.tiles.entries()) {
            assert.deepEqual(tile.at, start[j]);
            assert.deepEqual(fixed.tiles[j].at, start[j]);
            assert.deepEqual(tile.offset, [i % 16, (2 * i) % 16]);
            assert.deepEqual(fixed.tiles[j].offset, [0, 0]);
        }
    }
});
