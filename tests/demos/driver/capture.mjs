// Draws demos in Chrome for Testing, with PixiJS or with the web build of rpixi.

import { createHash } from 'node:crypto';

import { Chrome } from '../../visual/driver/chrome.mjs';
import { pageOf } from './pages.mjs';
import { decodePng } from './png.mjs';
import { serve } from './server.mjs';

const SIZE = [1280, 720];
const TIMEOUT = 180_000;
/** The last step of the performance measurement. */
const LAST_STEP = 600;

/** The size of the page. Demos that cannot be copied are enlarged by drawing more pixels. */
export function pageSize(demo, copies = 1) {
    const scale = demo.enlarge === 'canvas' ? Math.sqrt(copies) : 1;
    return SIZE.map((length) => length * scale);
}

/**
 * Draws the jobs, `workers` at a time, each in a page of its own.
 *
 * @param jobs - `{ demo, backend }`. `verbatim` leaves out the patches
 * @param options.page - returns the address for a job: `pageOf` or `rpixiPageOf` of pages.mjs
 * @param options.rpixi - directory with the web build of examples/demos
 * @param options.onResult - called with the job and its result as soon as it is there
 * @returns the version of Chrome
 */
export async function capture(manifest, jobs, { workers = 4, copies = 1, page = pageOf, rpixi, onResult }) {
    const queue = [...jobs];
    let version;
    const work = async () => {
        const state = { remote: [], uploads: new Map() };
        const server = await serve(manifest, {
            rpixi,
            onRemote: (url, file) => state.remote.push({ url, file }),
            onUpload: (path, body) => state.uploads.set(path, body),
        });
        let chrome;
        try {
            chrome = await Chrome.launch();
            version = chrome.version;
            for (let job = queue.shift(); job; job = queue.shift()) {
                state.remote.length = 0;
                state.uploads.clear();
                await onResult(job, await draw({ ...job, copies }, { chrome, server, state, address: page }));
            }
        } finally {
            await chrome?.close();
            await server.close();
        }
    };
    await Promise.all(Array.from({ length: Math.min(workers, jobs.length) }, work));
    return version;
}

async function draw(job, { chrome, server, state, address }) {
    const { demo, copies } = job;
    const page = await chrome.newPage();
    const result = { shots: [], order: [], errors: [] };
    try {
        const [width, height] = pageSize(demo, copies);
        await page.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false });
        await page.open(server.url + address(job));
        await page.evaluate(`(${waitForDemo})()`, { timeout: TIMEOUT });
        let last = 0;
        const advanceTo = async (step, take) => {
            const call = `(${advance})(${last}, ${step}, ${take})`;
            const { orders, ...shot } = await page.evaluate(call, { timeout: TIMEOUT });
            result.order.push(...orders);
            last = step;
            return shot;
        };
        for (const step of demo.shots) {
            const shot = { step, ...(await advanceTo(step, true)) };
            shot.pixels = new Uint8ClampedArray(state.uploads.get(`/shot/${step}`));
            state.uploads.delete(`/shot/${step}`);
            shot.hash = hashOf(shot);
            if (demo.page) {
                const { data } = await page.send('Page.captureScreenshot', { format: 'png' });
                shot.page = { ...decodePng(Buffer.from(data, 'base64')), background: shot.background, texts: [] };
                shot.page.hash = hashOf(shot.page);
            }
            result.shots.push(shot);
        }
        if (demo.gsap && copies === 1) await advanceTo(LAST_STEP, false);
        result.report = await page.evaluate('demo.report()');
        result.errors.push(...result.report.errors);
    } catch (error) {
        result.errors.push(error.message);
    } finally {
        result.remote = state.remote.slice();
        await page.close().catch(() => {});
    }
    return result;
}

/** Runs in the page. */
function waitForDemo() {
    return new Promise((resolve, reject) => {
        const wait = () => {
            if (globalThis.demo) globalThis.demo.ready.then(() => resolve(), reject);
            else (globalThis.demoShell?.real ?? globalThis).setTimeout(wait, 5);
        };
        wait();
    });
}

/** Runs in the page. */
async function advance(from, to, take) {
    const orders = [];
    let picture = {};
    for (let number = from + 1; number <= to; number++) {
        const taken = await globalThis.demo.step(number, take && number === to);
        orders.push((taken?.order ?? globalThis.demo.order).join(' '));
        if (taken) picture = taken;
    }
    const { pixels, order, ...rest } = picture;
    // Images in the HTML of the page are decoded late, and are blank until then.
    if (take) await Promise.all([...document.images].map((image) => image.decode().catch(() => {})));
    if (take) await fetch(`/shot/${to}`, { method: 'POST', body: pixels });
    return { ...rest, orders };
}

function hashOf({ pixels, texts, width, height }) {
    return createHash('sha256').update(pixels).update(JSON.stringify([texts, width, height])).digest('hex');
}
