// The addresses of the pages that run a demo. The viewer uses this file in the browser as well.

/** @param job.verbatim - leaves out the patches */
export function pageOf({ demo, backend, copies = 1, verbatim = false }) {
    const query = new URLSearchParams({
        source: demo.source,
        backend,
        copies: demo.enlarge === 'copies' ? copies : 1,
        input: JSON.stringify(demo.input),
        patched: demo.patched && backend === 'webgpu' && !verbatim ? 1 : 0,
    });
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
