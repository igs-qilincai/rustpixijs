import assert from 'node:assert/strict';
import { test } from 'node:test';
import { casesOf, readScenes } from '../driver/cases.mjs';
import { create } from '../scenes/nine-slice/pixi.js';

class Panel {
    position = { set: (x, y) => { this.at = [x, y]; } };
    constructor(options) { Object.assign(this, options); }
    setSize(width, height) { this.size = [width, height]; }
}

test('nine-slice variants share the starting layout and resize both axes', () => {
    const cases = casesOf(readScenes(), ['nine-slice']);
    assert.deepEqual(cases.map((c) => c.count).sort((a, b) => a - b), [100, 100, 1000, 1000, 10000, 10000]);
    const build = (variant) => {
        const PIXI = { NineSliceSprite: Panel, Texture: class {}, BufferImageSource: class {} };
        const panels = [];
        const stage = { addChild: (panel) => panels.push(panel) };
        const step = create({ PIXI, stage }, cases.find((c) => c.count === 100 && c.variant === variant));
        assert.equal(panels.length, 100);
        for (const panel of panels) {
            assert.equal(panel.texture, panels[0].texture);
            assert.deepEqual([panel.leftWidth, panel.topHeight, panel.rightWidth, panel.bottomHeight], [4, 4, 4, 4]);
        }
        return { panels, step };
    };
    const fixed = build('static');
    const moving = build('resizing');
    const layout = ({ panels }) => panels.map(({ size, at }) => [size, at]);
    const start = layout(fixed);
    assert.deepEqual(start, layout(moving));
    assert.deepEqual(start[0][0], [50, 30]);
    assert.deepEqual(start[16][0], [34, 14]);
    assert.deepEqual(start[32][0], [18, 30]);
    for (let i = 1; i <= 64; i++) {
        fixed.step(i);
        moving.step(i);
        assert.deepEqual(layout(fixed), start);
        for (const [j, panel] of moving.panels.entries()) {
            assert.deepEqual(panel.at, start[j][1]);
            assert.deepEqual(panel.size, start[(j + i) % 64][0]);
        }
    }
});
