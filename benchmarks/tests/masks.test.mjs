// Inspect the inputs to PixiJS without a browser. The browser tests compare the pictures with rpixi.

import assert from 'node:assert/strict';
import { test } from 'node:test';

import { casesOf, readScenes } from '../driver/cases.mjs';
import { create } from '../scenes/masks/pixi.js';

class Container {
    children = [];
    position = { set: (x, y) => { this.at = [x, y]; } };
    addChild(child) {
        this.children.push(child);
        return child;
    }
}

class Options {
    constructor(options) {
        Object.assign(this, options);
    }
}

class GraphicsContext {
    rect(...args) {
        this.rectangle = args;
        return this;
    }
    circle(...args) {
        this.circleArgs = args;
        return this;
    }
    fill() { return this; }
}

const PIXI = {
    Container,
    GraphicsContext,
    Graphics: class { constructor(context) { this.context = context; } },
    Sprite: class extends Container {
        constructor(options) {
            super();
            this.texture = options.texture ?? options;
        }
    },
    BufferImageSource: Options,
    Texture: Options,
    Rectangle: class {},
};

const scenes = readScenes();

for (const kind of ['rectangle', 'circle', 'sprite']) {
    test(`masks/${kind} moves the ten sprites and their mask as a unit`, () => {
        const cases = casesOf(scenes, [`masks/${kind}`]);
        assert.deepEqual(cases.filter((one) => !one.isBracket).map((one) => one.count), [10, 100, 500]);
        const stage = new Container();
        const change = create({ PIXI, stage }, cases[0]);
        assert.equal(stage.children.length, 10);
        const [first, second] = stage.children;
        assert.deepEqual(first.at, [801, 525]);
        assert.notEqual(first.mask, second.mask);
        for (const container of stage.children) {
            assert.equal(container.children.length, 11);
            assert.equal(container.children[10], container.mask);
            assert.deepEqual(container.children[0].at, [10, 10]);
            assert.deepEqual(container.children[9].at, [90, 30]);
        }
        if (kind === 'sprite') {
            assert.equal(first.mask.texture, second.mask.texture);
            const { width, height, resource } = first.mask.texture.source;
            assert.deepEqual([width, height], [100, 40]);
            const pixel = (x, y) => [...resource.slice((y * width + x) * 4, (y * width + x + 1) * 4)];
            assert.deepEqual(pixel(0, 20), [0, 0, 0, 255]);
            assert.deepEqual(pixel(50, 31), [128, 128, 128, 255]);
            assert.deepEqual(pixel(50, 20), [255, 255, 255, 255]);
        } else {
            assert.equal(first.mask.context, second.mask.context);
            if (kind === 'rectangle') assert.deepEqual(first.mask.context.rectangle, [12, 6, 76, 28]);
            else assert.deepEqual(first.mask.context.circleArgs, [50, 20, 30]);
        }
        const starts = stage.children.map((child) => child.at);
        for (const [step, offset] of [[1, -31], [63, 31], [64, -32], [65, -31]]) {
            change(step);
            for (const [i, [x, y]] of starts.entries()) assert.deepEqual(stage.children[i].at, [x + offset, y]);
        }
    });
}
