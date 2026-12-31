// The addresses of the pages that run a demo. The viewer uses this file in the browser as well.

/**
 * @param job.verbatim - leaves out the patches and corrections
 * @param job.isUncorrected - leaves out page/corrections.js, which pictures have for the demos with `wrong_on_webgpu`
 * @param job.measure - for the performance measurement: no corrections, nothing that is only there for checks, and
 * Canvas 2D as Chrome does it
 * @param job.hasTexts - false leaves the texts out of what is drawn
 * @param job.nodes - pictures without texts also say which pixels show which node
 */
export function pageOf({ demo, backend, copies = 1, verbatim, isUncorrected, measure, hasTexts = true, nodes }) {
    const isWebGpu = backend === 'webgpu';
    const query = new URLSearchParams({
        source: demo.source,
        backend,
        copies: demo.enlarge === 'copies' ? copies : 1,
        input: JSON.stringify(demo.input),
        patched: demo.patched && isWebGpu && !verbatim ? 1 : 0,
    });
    const isForPictures = copies === 1 && !measure && !verbatim && !isUncorrected;
    if (demo.wrong_on_webgpu && isWebGpu && isForPictures) query.set('corrected', 1);
    if (measure) query.set('measure', 1);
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
        input: JSON.stringify(demo.input),
        texts: hasTexts ? 1 : 0,
    });
    if (measure) query.set('measure', 1);
    return `/rpixi/index.html?${query}`;
}
