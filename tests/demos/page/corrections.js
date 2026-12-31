// Corrects what PixiJS draws wrong on WebGPU, in the pictures of the demos with `wrong_on_webgpu`. `run.mjs patches`
// proves that this is all that differs from WebGL. Performance measurements never use it.

import { KawaseBlurFilter } from 'pixi-filters';
import { TexturePool } from 'pixi.js';

// `KawaseBlurFilter` of pixi-filters 6.1.5 writes another value to the same UniformGroup before every pass. On WebGPU,
// PixiJS only keeps the last value of a group per frame. Here every value has a filter, and so a group, of its own.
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

// `SoftLightBlend` of PixiJS has the first two arguments of `select` in WGSL the wrong way round. In GLSL it is right.
const DARK = '2.0 * base * blend + base * base * (1.0 - 2.0 * blend)';
const LIGHT = 'sqrt(base) * (2.0 * blend - 1.0) + 2.0 * base * (1.0 - blend)';
const { createShaderModule } = GPUDevice.prototype;
GPUDevice.prototype.createShaderModule = function ({ code, ...rest }) {
    const corrected = code.replace(`select(${DARK}, ${LIGHT},`, `select(${LIGHT}, ${DARK},`);
    return createShaderModule.call(this, { ...rest, code: corrected });
};
