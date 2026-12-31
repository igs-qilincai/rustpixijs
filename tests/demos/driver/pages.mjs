// The addresses of the pages that run a demo. The viewer uses this file in the browser as well.

/**
 * @param job.verbatim - leaves out the patches
 * @param job.ownUniforms - see page/own-uniforms.js. Only for `run.mjs patches`
 * @param job.measure - leaves Canvas 2D as Chrome does it. For the performance measurement
 */
export function pageOf({ demo, backend, copies = 1, verbatim, ownUniforms, measure }) {
    const query = new URLSearchParams({
        source: demo.source,
        backend,
        copies: demo.enlarge === 'copies' ? copies : 1,
        input: JSON.stringify(demo.input),
        patched: demo.patched && backend === 'webgpu' && !verbatim ? 1 : 0,
    });
    if (ownUniforms) query.set('own_uniforms', 1);
    if (measure) query.set('measure', 1);
    return `/run.html?${query}`;
}

/** The page of rpixi. It has to offer `globalThis.demo` as page/runner.js does. */
export function rpixiPageOf({ demo, backend, copies = 1 }) {
    const query = new URLSearchParams({
        demo: demo.id,
        backend,
        copies: demo.enlarge === 'copies' ? copies : 1,
        input: JSON.stringify(demo.input),
    });
    return `/rpixi/index.html?${query}`;
}
