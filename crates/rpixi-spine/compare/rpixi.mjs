// Draws skeletons with the web build of examples/compare.rs.

import init, { Drawer } from '/web/compare.js';

let drawer;

/** Draws all shots and uploads them, run by run. */
globalThis.draw = async (job, upload) => {
    drawer ??= await Drawer.open(new URLSearchParams(location.search).get('backend'));
    const text = JSON.stringify(job);
    await drawer.load(text, new URL('/examples/', location.href).href);
    for (const index of job.runs.keys()) {
        const body = await drawer.draw(index);
        const { ok, status } = await fetch(`${upload}/${index}`, { method: 'POST', body });
        if (!ok) throw new Error(`the upload failed with status ${status}`);
    }
};

await init();
globalThis.isReady = true;
