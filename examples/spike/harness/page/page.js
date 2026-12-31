// Helpers the harness calls in the page.

/** Counts the draw calls that reach the browser API, whichever backend makes them. */
const drawCalls = { count: 0 };
for (const [type, name] of [
    [globalThis.GPURenderPassEncoder, 'drawIndexed'],
    [globalThis.WebGL2RenderingContext, 'drawElements'],
    [globalThis.WebGL2RenderingContext, 'drawElementsInstanced'],
]) {
    if (!type) continue;
    const original = type.prototype[name];
    type.prototype[name] = function (...args) {
        drawCalls.count++;
        return original.apply(this, args);
    };
}

function newCanvas() {
    const canvas = document.createElement('canvas');
    document.body.replaceChildren(canvas);
    return canvas;
}

const base64 = (bytes) => {
    let binary = '';
    for (let i = 0; i < bytes.length; i += 0x8000) {
        binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
    }
    return btoa(binary);
};

/** Loads a build. The optimized WASM file is the one that would be shipped. */
async function load(build) {
    const module = await import(`/builds/${build}/spike.js`);
    await module.default({ module_or_path: `/builds/${build}/spike_opt.wasm` });
    return module;
}

async function capture(spike, scene) {
    drawCalls.count = 0;
    const result = await spike.capture(scene);
    return {
        ...result,
        pixels: base64(result.pixels),
        browserDrawCalls: drawCalls.count,
        errors: spike.takeErrors().join(' | '),
    };
}

/** Presents a scene and reads the canvas back through a 2D context within the same task. */
function present(spike, canvas, scene) {
    const format = spike.present(scene);
    const copy = new OffscreenCanvas(canvas.width, canvas.height);
    const context = copy.getContext('2d', { willReadFrequently: true });
    context.drawImage(canvas, 0, 0);
    const pixels = new Uint8Array(context.getImageData(0, 0, canvas.width, canvas.height).data.buffer);
    return { format, pixels: base64(pixels), errors: spike.takeErrors().join(' | ') };
}
