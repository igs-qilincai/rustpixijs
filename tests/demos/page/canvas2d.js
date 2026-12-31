// Chrome draws a 2D canvas with the GPU or without it, as it sees fit, and the edges differ. For pictures, this decides
// for the latter. PixiJS and rpixi rasterize SVG files this way, and PixiJS also texts, so the performance measurement
// must not set it. The driver adds this to the page of rpixi as well.

(() => {
    if (globalThis.demoCanvas2d || new URLSearchParams(location.search).get('measure') === '1') return;
    globalThis.demoCanvas2d = true;
    for (const type of [HTMLCanvasElement, OffscreenCanvas]) {
        const { getContext } = type.prototype;
        type.prototype.getContext = function (kind, options) {
            return getContext.call(this, kind, kind === '2d' ? { ...options, willReadFrequently: true } : options);
        };
    }
})();
