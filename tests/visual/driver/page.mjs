// Runs inside Chrome: draws one scene at a time and uploads its pixels to the driver.

import init, { captureScene } from '/pkg/visual.js';

const ready = init();

/** Returns the record as JSON, or null if the scene is not written. */
globalThis.rpixiCapture = async ({ suite, id, control, backend, fault, upload }) => {
    await ready;
    const result = await captureScene(suite, id, control, backend, fault);
    if (!result) return null;
    const [record, pixels] = result;
    if (pixels) {
        const { ok, status } = await fetch(upload, { method: 'POST', body: pixels });
        if (!ok) throw new Error(`upload failed with status ${status}`);
    }
    return record;
};
