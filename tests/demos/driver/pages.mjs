// The addresses of the pages that run a demo. The viewer uses this file in the browser as well.

/** The input of a demo, with places on the page of its size. demos.toml has them for 1280 × 720 pixels. */
function inputOf({ input, enlarge }, copies) {
    // The page of an enlarged canvas is larger, and demos place things by its size. Copies scale the input themselves.
    const scale = enlarge === 'canvas' ? Math.sqrt(copies) : 1;
    return input.map((event) => {
        const { x, y, to } = event;
        if (x === undefined || scale === 1) return event;
        return { ...event, x: x * scale, y: y * scale, ...(to && { to: to.map((value) => value * scale) }) };
    });
}

/**
 * @param job.verbatim - leaves out the patches and corrections
 * @param job.isUncorrected - leaves out page/corrections.js, which pictures have for the demos with `wrong_on_webgpu`
 * @param job.measure - for the performance measurement: no corrections, nothing that is only there for checks, and
 * Canvas 2D as Chrome does it
 * @param job.asChrome - does not correct the weight of glyphs; see page/takeover.js
 * @param job.hasTexts - false leaves the texts out of what is drawn
 * @param job.nodes - pictures without texts also say which pixels show which node
 */
export function pageOf({ demo, backend, copies = 1, ...options }) {
    const { verbatim, isUncorrected, measure, asChrome, hasTexts = true, nodes } = options;
    const isWebGpu = backend === 'webgpu';
    const query = new URLSearchParams({
        source: demo.source,
        backend,
        copies: demo.enlarge === 'copies' ? copies : 1,
        input: JSON.stringify(inputOf(demo, copies)),
        patched: demo.patched && isWebGpu && !verbatim ? 1 : 0,
    });
    const isForPictures = copies === 1 && !measure && !verbatim && !isUncorrected;
    if (demo.wrong_on_webgpu && isWebGpu && isForPictures) query.set('corrected', 1);
    if (measure) query.set('measure', 1);
    if (asChrome) query.set('glyphs', 'chrome');
    if (!hasTexts) query.set('texts', 0);
    if (nodes && !hasTexts) query.set('nodes', 1);
    return `/run.html?${query}`;
}

/** The page of rpixi. It has to offer `globalThis.demo` as page/runner.js does. */
export function rpixiPageOf({ demo, backend, copies = 1, measure, hasTexts = true }) {
    const query = new URLSearchParams({
        demo: demo.id,
        backend,
        copies: demo.enlarge === 'copies' ? copies : 1,
        input: JSON.stringify(inputOf(demo, copies)),
        texts: hasTexts ? 1 : 0,
    });
    if (measure) query.set('measure', 1);
    return `/rpixi/index.html?${query}`;
}
