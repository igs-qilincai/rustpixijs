// Finds out what Chrome and wgpu support. Nothing here is a pass or fail criterion.
import { runDesktop } from './build.mjs';
import { withChrome } from './chrome.mjs';
import { withServer } from './server.mjs';
import { setTimeout as sleep } from 'node:timers/promises';

const LOADS = [
    ['empty page', 'none', 0],
    ['webgl', 'webgl', 1],
    ['webgl, heavy', 'webgl', 2000],
    ['webgpu', 'webgpu', 1],
    ['webgpu, heavy', 'webgpu', 2000],
];

const RESTORED = 'api, restored before the renderer looked';

const mode = (headless) => (headless ? 'headless' : 'headed');

/** Runs in the page. */
async function describeApis() {
    const adapter = await navigator.gpu?.requestAdapter();
    const gl = document.createElement('canvas').getContext('webgl2');
    const debug = gl?.getExtension('WEBGL_debug_renderer_info');
    return {
        crossOriginIsolated,
        webgpu: adapter && {
            vendor: adapter.info.vendor,
            architecture: adapter.info.architecture,
            isFallbackAdapter: adapter.info.isFallbackAdapter,
            canvasFormat: navigator.gpu.getPreferredCanvasFormat(),
            maxSampledTexturesPerShaderStage: adapter.limits.maxSampledTexturesPerShaderStage,
            maxSamplersPerShaderStage: adapter.limits.maxSamplersPerShaderStage,
            features: [...adapter.features].sort(),
        },
        webgl2: gl && {
            renderer: gl.getParameter(debug.UNMASKED_RENDERER_WEBGL),
            maxTextureImageUnits: gl.getParameter(gl.MAX_TEXTURE_IMAGE_UNITS),
            maxCombinedTextureImageUnits: gl.getParameter(gl.MAX_COMBINED_TEXTURE_IMAGE_UNITS),
            timerQuery: gl.getSupportedExtensions().includes('EXT_disjoint_timer_query_webgl2'),
        },
    };
}

/** Times passes through wgpu, and by adding queries to its passes from outside. */
async function timestamps(build) {
    const { requestDevice } = GPUAdapter.prototype;
    let device;
    GPUAdapter.prototype.requestDevice = async function (descriptor = {}) {
        const requiredFeatures = new Set([...(descriptor.requiredFeatures ?? []), 'timestamp-query']);
        device = await requestDevice.call(this, { ...descriptor, requiredFeatures: [...requiredFeatures] });
        return device;
    };
    const module = await load(build);
    const spike = await module.Spike.create(newCanvas(), 'webgpu');
    const viaWgpu = [...(await spike.timePasses())];

    const querySet = device.createQuerySet({ type: 'timestamp', count: 2 });
    const { beginRenderPass } = GPUCommandEncoder.prototype;
    GPUCommandEncoder.prototype.beginRenderPass = function (descriptor) {
        const timestampWrites = { querySet, beginningOfPassWriteIndex: 0, endOfPassWriteIndex: 1 };
        return beginRenderPass.call(this, { ...descriptor, timestampWrites });
    };
    await spike.capture('sprites');
    const resolved = device.createBuffer({ size: 16, usage: GPUBufferUsage.QUERY_RESOLVE | GPUBufferUsage.COPY_SRC });
    const readback = device.createBuffer({ size: 16, usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ });
    const encoder = device.createCommandEncoder();
    encoder.resolveQuerySet(querySet, 0, 2, resolved, 0);
    encoder.copyBufferToBuffer(resolved, 0, readback, 0, 16);
    device.queue.submit([encoder.finish()]);
    await readback.mapAsync(GPUMapMode.READ);
    const [begin, end] = new BigUint64Array(readback.getMappedRange());
    return { viaWgpu, injected: Number(end - begin), errors: spike.takeErrors() };
}

/** Prepares a renderer whose context is about to be lost. */
async function beforeLoss(build, backend) {
    globalThis.spikeModule = await load(build);
    globalThis.canvas = newCanvas();
    globalThis.events = [];
    for (const type of ['webglcontextlost', 'webglcontextrestored']) {
        canvas.addEventListener(type, (event) => {
            event.preventDefault();
            events.push(type);
        });
    }
    globalThis.spike = await spikeModule.Spike.create(canvas, backend);
    globalThis.before = (await capture(spike, 'sprites')).pixels;
    present(spike, canvas, 'sprites');
}

async function loseThroughApi(backend, restore) {
    if (backend === 'webgpu') {
        spike.destroy();
        return;
    }
    const happened = (type) => new Promise((resolve) => canvas.addEventListener(type, resolve, { once: true }));
    const extension = canvas.getContext('webgl2').getExtension('WEBGL_lose_context');
    const lost = happened('webglcontextlost');
    extension.loseContext();
    if (!restore) {
        globalThis.loseContext = extension;
        return;
    }
    await lost;
    const restored = happened('webglcontextrestored');
    // Restoring is only allowed once the event has been handled.
    setTimeout(() => extension.restoreContext());
    await restored;
}

/** Reports what the renderer notices, then replaces it. */
async function afterLoss() {
    // Once WASM code has trapped, its promises stay pending forever.
    const settle = async (work) => {
        try {
            return await Promise.race([work(), pause(12_000).then(() => 'never finished')]);
        } catch (error) {
            return `${error.name}: ${error.message}`.split('\n')[0];
        }
    };
    const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
    const same = ({ pixels, errors }) => (pixels === before ? 'same picture' : 'wrong picture') + (errors && `, ${errors}`);

    const result = { events: [...events], 'lostReason()': spike.lostReason() ?? 'none' };
    result['present after'] = await settle(() => `returned ${spike.present('sprites')}`);
    result['capture after'] = await settle(async () => same(await capture(spike, 'sprites')));
    result['free after'] = await settle(() => spike.free() ?? 'ok');
    globalThis.loseContext?.restoreContext();
    await pause(1000);
    result.events = [...events];
    for (const [name, target] of [['same canvas', () => canvas], ['new canvas', newCanvas]]) {
        result[`new renderer, ${name}`] = await settle(async () => {
            const replacement = await spikeModule.Spike.create(target(), 'auto');
            return `${replacement.info().backend}, ${same(await capture(replacement, 'sprites'))}`;
        });
    }
    return result;
}

/**
 * Counts animation frames while `iterations` of a shader loop are drawn to a canvas in each of them,
 * then measures how long the GPU needs to catch up. A long delay means that the frame rate is not
 * limited by the GPU and says nothing about its speed.
 */
async function frameRate(api, iterations) {
    const canvas = newCanvas();
    canvas.width = canvas.height = 512;
    let draw = () => {};
    let finish = async () => {};
    if (api === 'webgl') {
        const gl = canvas.getContext('webgl2');
        const program = gl.createProgram();
        for (const [type, source] of [
            [gl.VERTEX_SHADER, 'void main() { gl_Position = vec4(ivec2(gl_VertexID % 2, gl_VertexID / 2) * 4 - 1, 0, 1); }'],
            [
                gl.FRAGMENT_SHADER,
                `precision highp float; uniform float shade; out vec4 color;
                void main() {
                    float x = gl_FragCoord.x;
                    for (int i = 0; i < ${iterations}; i++) x = sin(x + shade);
                    color = vec4(shade, x, 0, 1);
                }`,
            ],
        ]) {
            const shader = gl.createShader(type);
            gl.shaderSource(shader, `#version 300 es\n${source}`);
            gl.compileShader(shader);
            gl.attachShader(program, shader);
        }
        gl.linkProgram(program);
        gl.useProgram(program);
        const shade = gl.getUniformLocation(program, 'shade');
        draw = (value) => {
            gl.uniform1f(shade, value);
            gl.drawArrays(gl.TRIANGLES, 0, 3);
        };
        finish = async () => gl.readPixels(0, 0, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, new Uint8Array(4));
    } else if (api === 'webgpu') {
        const device = await (await navigator.gpu.requestAdapter()).requestDevice();
        const context = canvas.getContext('webgpu');
        const format = navigator.gpu.getPreferredCanvasFormat();
        context.configure({ device, format });
        const module = device.createShaderModule({
            code: `
                @group(0) @binding(0) var<uniform> shade: f32;
                @vertex fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
                    return vec4f(vec2f(f32(i % 2), f32(i / 2)) * 4 - 1, 0, 1);
                }
                @fragment fn fragment(@builtin(position) position: vec4f) -> @location(0) vec4f {
                    var x = position.x;
                    for (var i = 0; i < ${iterations}; i++) { x = sin(x + shade); }
                    return vec4f(shade, x, 0, 1);
                }`,
        });
        const pipeline = device.createRenderPipeline({
            layout: 'auto',
            vertex: { module },
            fragment: { module, targets: [{ format }] },
        });
        const buffer = device.createBuffer({ size: 4, usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST });
        const bindGroup = device.createBindGroup({
            layout: pipeline.getBindGroupLayout(0),
            entries: [{ binding: 0, resource: { buffer } }],
        });
        draw = (value) => {
            device.queue.writeBuffer(buffer, 0, new Float32Array([value]));
            const encoder = device.createCommandEncoder();
            const view = context.getCurrentTexture().createView();
            const pass = encoder.beginRenderPass({ colorAttachments: [{ view, loadOp: 'clear', storeOp: 'store' }] });
            pass.setPipeline(pipeline);
            pass.setBindGroup(0, bindGroup);
            pass.draw(3);
            pass.end();
            device.queue.submit([encoder.finish()]);
        };
        finish = () => device.queue.onSubmittedWorkDone();
    }
    const run = (duration) =>
        new Promise((resolve) => {
            const start = performance.now();
            let frames = 0;
            const step = () => {
                draw((frames++ % 256) / 255);
                const elapsed = performance.now() - start;
                if (elapsed < duration) requestAnimationFrame(step);
                else resolve(`${Math.round((frames / elapsed) * 1000)} fps`);
            };
            requestAnimationFrame(step);
            setTimeout(() => resolve(`stalled after ${frames} frames`), duration + 3000);
        });
    await run(500);
    const rate = await run(2000);
    const end = performance.now();
    await finish();
    return `${rate}, +${Math.round(performance.now() - end)} ms`;
}

export async function probe(build) {
    const data = { desktop: await runDesktop('probe') };
    await withServer(async (port) => {
        const url = `http://localhost:${port}/index.html`;
        const inPage = (options, fn, ...args) =>
            withChrome(options, async (browser) => (await browser.open(url)).call(fn, ...args));

        data.apis = {};
        for (const headless of [true, false]) data.apis[mode(headless)] = await inPage({ headless }, describeApis);

        data.timestamps = {};
        for (const flags of [[], ['--enable-webgpu-developer-features']]) {
            data.timestamps[flags[0] ?? 'default'] = await inPage({ flags }, timestamps, build);
        }

        data.loss = [];
        for (const backend of ['webgl', 'webgpu']) {
            for (const cause of ['api', 'GPU process crash', ...(backend === 'webgl' ? [RESTORED] : [])]) {
                await withChrome({}, async (browser) => {
                    const page = await browser.open(url);
                    await page.call(beforeLoss, build, backend);
                    if (cause === 'GPU process crash') browser.crashGpuProcess();
                    else await page.call(loseThroughApi, backend, cause === RESTORED);
                    await sleep(1500);
                    const result = await page.call(afterLoss);
                    data.loss.push({ backend, cause, ...result, console: page.messages });
                });
            }
        }

        data.frameRates = [];
        for (const headless of [true, false]) {
            for (const flags of [
                [],
                ['--disable-frame-rate-limit'],
                ['--disable-gpu-vsync'],
                ['--disable-frame-rate-limit', '--disable-gpu-vsync'],
            ]) {
                const row = { mode: mode(headless), flags: flags.join(' ') };
                for (const [name, api, iterations] of LOADS) {
                    row[name] = await inPage({ headless, flags }, frameRate, api, iterations);
                }
                data.frameRates.push(row);
            }
        }
    });
    console.dir({ ...data, frameRates: undefined }, { depth: null, maxStringLength: 300 });
    console.table(data.frameRates);
    return { data, failures: [] };
}
