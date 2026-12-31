// Notes what goes wrong in the page of a demo, and which backend draws. It runs before everything else. The driver adds it
// to the page of rpixi as well, so that the verdict does not depend on what a port reports about itself.

(() => {
    if (globalThis.demoWitness) return;
    const errors = [];
    const warnings = [];
    const devices = new Set();
    /** Canvases with the context they got. */
    const canvases = new Map();

    const textOf = (values) => values.map((value) => String(value?.stack ?? value)).join(' ');
    addEventListener('error', (event) => errors.push(event.message ?? 'a resource failed to load'), true);
    addEventListener('unhandledrejection', ({ reason }) => errors.push(textOf([reason])));
    const { error, warn, assert } = console;
    console.error = (...values) => {
        errors.push(textOf(values));
        error.apply(console, values);
    };
    console.warn = (...values) => {
        warnings.push(textOf(values));
        warn.apply(console, values);
    };
    console.assert = (condition, ...values) => {
        if (!condition) errors.push(`assertion failed: ${textOf(values)}`);
        assert.call(console, condition, ...values);
    };

    if (globalThis.GPUAdapter) {
        const { requestDevice } = GPUAdapter.prototype;
        GPUAdapter.prototype.requestDevice = async function (...values) {
            const device = await requestDevice.apply(this, values);
            devices.add(device);
            device.addEventListener('uncapturederror', ({ error }) => errors.push(`WebGPU: ${error.message}`));
            // Also when the page destroys the device itself: nothing is drawn from then on, and no error says so.
            device.lost.then(({ reason, message }) => errors.push(`the WebGPU device is lost (${reason}): ${message}`));
            return device;
        };
    }
    /** The canvases on the page that are drawn through an OffscreenCanvas. */
    const elementOf = new WeakMap();
    const { transferControlToOffscreen } = HTMLCanvasElement.prototype;
    HTMLCanvasElement.prototype.transferControlToOffscreen = function () {
        const canvas = transferControlToOffscreen.call(this);
        elementOf.set(canvas, this);
        return canvas;
    };
    for (const type of [HTMLCanvasElement, OffscreenCanvas]) {
        const { getContext } = type.prototype;
        type.prototype.getContext = function (kind, ...rest) {
            const context = getContext.call(this, kind, ...rest);
            const element = elementOf.get(this) ?? this;
            if (context && element instanceof HTMLCanvasElement && !canvases.has(element)) {
                canvases.set(element, { kind, context });
                this.addEventListener('webglcontextlost', () => {
                    // PixiJS tries WebGL on a canvas of its own first, and drops that context on purpose.
                    if (element.isConnected) errors.push('the WebGL context is lost');
                });
            }
            return context;
        };
    }

    const checkWebGl = (gl) => {
        const { canvas } = gl;
        for (let code = gl.getError(); code !== gl.NO_ERROR; code = gl.getError()) {
            errors.push(`WebGL: error 0x${code.toString(16)}`);
            if (gl.isContextLost()) break;
        }
        if (gl.drawingBufferWidth !== canvas.width || gl.drawingBufferHeight !== canvas.height) {
            const size = `${gl.drawingBufferWidth} × ${gl.drawingBufferHeight}`;
            errors.push(`WebGL only draws ${size} pixels of ${canvas.width} × ${canvas.height}`);
        }
    };

    globalThis.demoWitness = {
        errors,
        warnings,
        /** Waits for errors that are still on their way. */
        async finish() {
            await Promise.all([...devices].map((device) => device.queue.onSubmittedWorkDone().catch(() => {})));
            const shown = [...canvases].filter(([canvas, { kind }]) => canvas.isConnected && /^web/.test(kind));
            for (const [, { kind, context }] of shown) if (kind === 'webgl2') checkWebGl(context);
            return { errors, warnings, backends: [...new Set(shown.map(([, { kind }]) => kind))] };
        },
    };
})();
