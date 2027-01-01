// Known draw calls and passes, made without either library.

import assert from 'node:assert/strict';
import { after, before, test } from 'node:test';

import { webDirectory } from '../../driver/build.mjs';
import { Chrome, GPU_TIMES } from '../../driver/chrome.mjs';
import { serve } from '../../driver/server.mjs';

let server;
let chrome;
let page;

before(async () => {
    server = await serve(webDirectory(true));
    chrome = await Chrome.launch({ headless: true, flags: [GPU_TIMES] });
    page = await chrome.openPage();
});
after(async () => {
    await chrome?.close();
    await server?.close();
});

/** Runs a function in a new page that has none of our scripts yet. */
async function inPage(run) {
    await page.open(`${server.url}/page/size.js`);
    return page.evaluate(`(${run})()`);
}

test('draw calls of WebGPU are counted by kind, with bundles as often as they are used', async () => {
    const counts = await inPage(async () => {
        const { countDraws } = await import('/page/draws.js');
        const draws = countDraws();
        const adapter = await navigator.gpu.requestAdapter();
        const device = await adapter.requestDevice();
        const code = `@vertex fn v() -> @builtin(position) vec4f { return vec4f(); }
            @fragment fn f() -> @location(0) vec4f { return vec4f(1); }`;
        const module = device.createShaderModule({ code });
        const format = 'rgba8unorm';
        const pipeline = device.createRenderPipeline({
            layout: 'auto',
            vertex: { module },
            fragment: { module, targets: [{ format }] },
        });
        const index = device.createBuffer({ size: 12, usage: GPUBufferUsage.INDEX });
        const indirect = device.createBuffer({ size: 20, usage: GPUBufferUsage.INDIRECT });
        const size = [4, 4];
        const texture = device.createTexture({ size, format, usage: GPUTextureUsage.RENDER_ATTACHMENT });
        const prepare = (encoder) => {
            encoder.setPipeline(pipeline);
            encoder.setIndexBuffer(index, 'uint32');
        };
        const bundles = device.createRenderBundleEncoder({ colorFormats: [format] });
        prepare(bundles);
        bundles.draw(3);
        bundles.drawIndexed(3, 5);
        const bundle = bundles.finish();

        // Nothing counts that came before.
        draws.reset();
        const encoder = device.createCommandEncoder();
        const attachment = { view: texture.createView(), loadOp: 'clear', storeOp: 'store' };
        const pass = encoder.beginRenderPass({ colorAttachments: [attachment] });
        prepare(pass);
        pass.draw(3);
        pass.draw(3, 2);
        pass.drawIndexed(3);
        pass.drawIndirect(indirect, 0);
        pass.drawIndexedIndirect(indirect, 0);
        pass.executeBundles([bundle, bundle]);
        pass.executeBundles([bundle]);
        pass.end();
        device.queue.submit([encoder.finish()]);
        await device.queue.onSubmittedWorkDone();
        return draws.counts;
    });
    assert.deepEqual(counts, { all: 11, indexed: 5, instanced: 4, bundled: 6, passes: 1 });
});

test('draw calls of WebGL2 are counted by kind', async () => {
    const result = await inPage(async () => {
        const { countDraws } = await import('/page/draws.js');
        const draws = countDraws();
        const gl = document.createElement('canvas').getContext('webgl2');
        gl.drawArrays(gl.TRIANGLES, 0, 3);
        gl.drawArraysInstanced(gl.TRIANGLES, 0, 3, 1);
        gl.drawArraysInstanced(gl.TRIANGLES, 0, 3, 4);
        gl.drawElements(gl.TRIANGLES, 3, gl.UNSIGNED_SHORT, 0);
        gl.drawRangeElements(gl.TRIANGLES, 0, 2, 3, gl.UNSIGNED_SHORT, 0);
        gl.drawElementsInstanced(gl.TRIANGLES, 3, gl.UNSIGNED_SHORT, 0, 2);
        gl.bindFramebuffer(gl.FRAMEBUFFER, null);
        const plain = draws.counts;
        draws.reset();
        // Three in one. The same object is returned each time.
        for (let i = 0; i < 2; i++) gl.getExtension('WEBGL_multi_draw');
        const { multiDrawArraysWEBGL } = gl.getExtension('WEBGL_multi_draw');
        const [firsts, counts] = [new Int32Array(3), new Int32Array([3, 3, 3])];
        gl.getExtension('WEBGL_multi_draw').multiDrawArraysWEBGL(gl.TRIANGLES, firsts, 0, counts, 0, 3);
        return { plain, several: draws.counts, error: gl.getError(), exists: Boolean(multiDrawArraysWEBGL) };
    });
    assert.deepEqual(result.plain, { all: 6, indexed: 3, instanced: 2, bundled: 0, passes: 1 });
    assert.equal(result.exists, true);
    assert.deepEqual(result.several, { all: 3, indexed: 0, instanced: 0, bundled: 0, passes: 0 });
});

test('every pass gets its times, and the device what it was asked for', async () => {
    const result = await inPage(async () => {
        const [{ timePasses, timesOfFrames }, { watchDevices }] = await Promise.all([
            import('/page/gpu-time.js'),
            import('/page/gpu.js'),
        ]);
        const describe = ({ features, limits }) => {
            const all = {};
            for (const name in limits) all[name] = limits[name];
            return { features: [...features].sort(), limits: all };
        };
        const open = async () => {
            const adapter = await navigator.gpu.requestAdapter();
            const requiredLimits = { maxTextureDimension2D: adapter.limits.maxTextureDimension2D };
            return adapter.requestDevice({ requiredFeatures: ['float32-filterable'], requiredLimits });
        };
        const plain = describe(await open());
        const passes = timePasses();
        watchDevices(['timestamp-query']);
        const device = await open();
        const watched = describe(device);
        const usage = GPUTextureUsage.RENDER_ATTACHMENT;
        const texture = device.createTexture({ size: [512, 512], format: 'rgba8unorm', usage });
        const begin = (encoder) => {
            const attachment = { view: texture.createView(), loadOp: 'clear', storeOp: 'store' };
            return encoder.beginRenderPass({ colorAttachments: [attachment] });
        };
        // Warming up is not noted.
        const early = device.createCommandEncoder();
        begin(early).end();
        device.queue.submit([early.finish()]);
        passes.start();
        for (const count of [1, 3, 0, 2]) {
            const encoder = device.createCommandEncoder();
            for (let i = 0; i < count; i++) begin(encoder).end();
            device.queue.submit([encoder.finish()]);
            passes.nextFrame();
        }
        await device.queue.onSubmittedWorkDone();
        const noted = await passes.take(device);
        const isInOrder = noted.every(({ begin, end }) => begin > 0n && end >= begin);
        return { plain, watched, isInOrder, frames: noted.map(({ frame }) => frame), times: timesOfFrames(noted, 4) };
    });
    assert.deepEqual(result.frames, [0, 1, 1, 1, 3, 3]);
    assert.equal(result.isInOrder, true);
    assert.equal(result.times[2], 0);
    assert.ok(result.times.every((time) => time >= 0 && time < 1000));
    // Only the timestamps are added. Nothing else may change, or something else would be measured.
    assert.deepEqual(result.watched.limits, result.plain.limits);
    const { features } = result.plain;
    assert.deepEqual(result.watched.features, [...features, 'timestamp-query'].sort());
    assert.ok(!features.includes('timestamp-query'));
});
