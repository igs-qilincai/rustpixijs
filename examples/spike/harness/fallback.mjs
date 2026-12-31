// Checks which backend is picked when parts of WebGPU are missing.
import { buildWeb } from './build.mjs';
import { withChrome } from './chrome.mjs';
import { compare } from './image.mjs';
import { withServer } from './server.mjs';

// Browsers expose navigator.gpu only in secure contexts, and plain HTTP is one only on localhost.
const INSECURE_HOST = 'insecure.test';

const rejectDevice = () => {
    GPUAdapter.prototype.requestDevice = () => Promise.reject(new DOMException('injected', 'OperationError'));
};

const SCENARIOS = [
    { name: 'WebGPU works', expected: 'BrowserWebGpu' },
    { name: 'no navigator.gpu', host: INSECURE_HOST, expected: 'Gl' },
    { name: 'no adapter', flags: ['--disable-features=WebGPUService'], expected: 'Gl' },
    { name: 'no device', preload: rejectDevice, expected: 'Gl' },
    { name: 'neither API', flags: ['--disable-gpu'], expected: 'error' },
    { name: 'no navigator.gpu', variant: 'webgpu', host: INSECURE_HOST, expected: 'error' },
    { name: 'no adapter', variant: 'webgpu', flags: ['--disable-features=WebGPUService'], expected: 'error' },
    { name: 'WebGPU works', variant: 'webgl', expected: 'Gl' },
];

/** Runs in the page. */
async function openAndCapture(build) {
    const facts = { 'navigator.gpu': 'gpu' in navigator, adapter: false };
    try {
        facts.adapter = Boolean(await navigator.gpu?.requestAdapter());
    } catch {
        // No adapter either way.
    }
    const module = await load(build);
    facts.detectWithWgpu = await module.detectWithWgpu(newCanvas()).catch((error) => `error: ${error.message}`);
    try {
        const spike = await module.Spike.create(newCanvas(), 'auto');
        const { backend, skipped } = spike.info();
        return { ...facts, backend, skipped, capture: await capture(spike, 'sprites') };
    } catch (error) {
        return { ...facts, backend: 'error', skipped: error.message };
    }
}

export async function fallback(build) {
    const builds = {
        both: build,
        webgpu: (await buildWeb('webgpu')).id,
        webgl: (await buildWeb('webgl')).id,
    };
    const data = [];
    const failures = [];
    let reference;
    await withServer(async (port) => {
        for (const { name, variant = 'both', host = 'localhost', flags = [], preload, expected } of SCENARIOS) {
            const allFlags = [...flags, `--host-resolver-rules=MAP ${INSECURE_HOST} 127.0.0.1`];
            await withChrome({ flags: allFlags }, async (browser) => {
                const page = await browser.open(`http://${host}:${port}/index.html`, preload);
                const { capture, ...result } = await page.call(openAndCapture, builds[variant]);
                const label = `${variant} build, ${name}`;
                const row = { build: variant, scenario: name, ...result };
                if (capture) {
                    const pixels = Buffer.from(capture.pixels, 'base64');
                    reference ??= pixels;
                    const { max, different } = compare(pixels, reference);
                    row.difference = `${max.join(' ')}, ${different} px`;
                    if (max.some((value) => value > 2)) failures.push(`${label}: differs from WebGPU`);
                    if (capture.problems || capture.errors) {
                        failures.push(`${label}: ${capture.problems} ${capture.errors}`);
                    }
                }
                if (result.backend !== expected) failures.push(`${label}: ${result.backend}, not ${expected}`);
                data.push(row);
            });
        }
    });
    console.table(data.map(({ skipped, ...row }) => row));
    for (const { build, scenario, skipped } of data) {
        if (skipped) console.log(`${build} build, ${scenario}: ${skipped}`);
    }
    return { data, failures };
}
