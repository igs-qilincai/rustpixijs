// Only for `run.mjs patches`, which shows with it why shadows differ between the backends of PixiJS. Pictures that rpixi
// is compared with and performance measurements never use it.
//
// `KawaseBlurFilter` of pixi-filters 6.1.5 writes another value to the same UniformGroup before every pass. On WebGPU,
// PixiJS only keeps the last value of a group per frame. Here every value has a filter, and so a group, of its own.

import { KawaseBlurFilter } from 'pixi-filters';
import { TexturePool } from 'pixi.js';

const { apply } = KawaseBlurFilter.prototype;
const passes = new Map();

function passOf({ clamp, pixelSizeX: x, pixelSizeY: y }, kernel, { width, height }) {
    const key = [clamp, x, y, kernel, width, height].join();
    if (!passes.has(key)) passes.set(key, new KawaseBlurFilter({ strength: [kernel], clamp, pixelSize: { x, y } }));
    return passes.get(key);
}

KawaseBlurFilter.prototype.apply = function (manager, input, output, clear) {
    const kernels = this.strength === 0 ? this.kernels.slice(0, 1) : this.kernels;
    const spare = TexturePool.getSameSizeTexture(input);
    let [source, target] = [input, spare];
    kernels.forEach((kernel, i) => {
        const isLast = i === kernels.length - 1;
        apply.call(passOf(this, kernel, input.source), manager, source, isLast ? output : target, isLast ? clear : true);
        [source, target] = [target, source];
    });
    TexturePool.returnTexture(spare);
};
