// Copies pixels through a texture of the requested backend. The test double uses this to show that
// the browser really offers the backend and that reading back keeps every byte.

async function openWebGpu() {
    const adapter = await navigator.gpu?.requestAdapter();
    if (!adapter) throw new Error('navigator.gpu has no adapter');
    return adapter;
}

function openWebGl2() {
    const gl = new OffscreenCanvas(1, 1).getContext('webgl2');
    if (!gl) throw new Error('there is no webgl2 context');
    return gl;
}

function closeWebGl2(gl) {
    gl.getExtension('WEBGL_lose_context')?.loseContext();
}

export async function describeAdapter(backend) {
    if (backend === 'webgpu') {
        const { vendor, architecture, isFallbackAdapter } = (await openWebGpu()).info;
        return `${vendor} ${architecture}${isFallbackAdapter ? ' (fallback)' : ''}`.trim();
    }
    const gl = openWebGl2();
    const info = gl.getExtension('WEBGL_debug_renderer_info');
    const name = gl.getParameter(info ? info.UNMASKED_RENDERER_WEBGL : gl.RENDERER);
    closeWebGl2(gl);
    return name;
}

export function roundTrip(backend, width, height, rgba) {
    // The bytes are a view of WebAssembly memory, which may move before an await returns.
    const pixels = rgba.slice();
    return backend === 'webgpu'
        ? throughWebGpu(width, height, pixels)
        : throughWebGl2(width, height, pixels);
}

async function throughWebGpu(width, height, pixels) {
    const device = await (await openWebGpu()).requestDevice();
    const size = { width, height };
    const texture = device.createTexture({
        size,
        format: 'rgba8unorm',
        usage: GPUTextureUsage.COPY_DST | GPUTextureUsage.COPY_SRC,
    });
    device.queue.writeTexture({ texture }, pixels, { bytesPerRow: width * 4 }, size);

    const bytesPerRow = Math.ceil((width * 4) / 256) * 256;
    const buffer = device.createBuffer({
        size: bytesPerRow * height,
        usage: GPUBufferUsage.COPY_DST | GPUBufferUsage.MAP_READ,
    });
    const encoder = device.createCommandEncoder();
    encoder.copyTextureToBuffer({ texture }, { buffer, bytesPerRow }, size);
    device.queue.submit([encoder.finish()]);
    await buffer.mapAsync(GPUMapMode.READ);

    const padded = new Uint8Array(buffer.getMappedRange());
    const result = new Uint8Array(width * height * 4);
    for (let y = 0; y < height; y++) {
        const start = y * bytesPerRow;
        result.set(padded.subarray(start, start + width * 4), y * width * 4);
    }
    device.destroy();
    return result;
}

async function throughWebGl2(width, height, pixels) {
    const gl = openWebGl2();
    const texture = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, texture);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA8, width, height, 0, gl.RGBA, gl.UNSIGNED_BYTE, pixels);
    gl.bindFramebuffer(gl.FRAMEBUFFER, gl.createFramebuffer());
    gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, texture, 0);
    if (gl.checkFramebufferStatus(gl.FRAMEBUFFER) !== gl.FRAMEBUFFER_COMPLETE) {
        throw new Error('the framebuffer is incomplete');
    }
    const result = new Uint8Array(width * height * 4);
    gl.readPixels(0, 0, width, height, gl.RGBA, gl.UNSIGNED_BYTE, result);
    closeWebGl2(gl);
    return result;
}
