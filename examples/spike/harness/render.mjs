// Renders every scene on Metal, WebGPU and WebGL2 and compares the pictures.
import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

import { runDesktop } from './build.mjs';
import { WINDOWS, withChrome } from './chrome.mjs';
import { compare, encodePng, premultiply } from './image.mjs';
import { withServer } from './server.mjs';

// SwiftShader rasterizes on the CPU. It shows how much a different implementation may deviate; the
// other runs all end up on the same GPU and the same Metal driver.
const SOFTWARE = 'chrome webgl software';
const BROWSER_RUNS = {
    'chrome webgpu headless': { backend: 'webgpu' },
    'chrome webgl headless': { backend: 'webgl' },
    'chrome webgpu headed': { backend: 'webgpu', headless: false },
    'chrome webgl headed': { backend: 'webgl', headless: false },
    [SOFTWARE]: { backend: 'webgl', flags: ['--disable-gpu', '--enable-unsafe-swiftshader'] },
};

async function metal(mode, directory) {
    const lines = await runDesktop(mode, directory);
    const [device] = lines;
    const pictures = {};
    for (const line of lines.filter(({ scene }) => scene)) {
        const pixels = new Uint8Array(await readFile(join(directory, `${line.scene}.rgba`)));
        pictures[line.scene] = { ...line, pixels };
    }
    const surfaceProblems = lines.map((line) => line.surfaceSizeProblems).filter(Boolean);
    return { device, pictures, surfaceProblems };
}

/** Runs in the page. Tries sizes a canvas cannot have, and presenting without a device. */
async function checkSurface(build, backend) {
    const module = await load(build);
    const open = () => module.Spike.create(newCanvas(), backend);
    const problems = [];
    const spike = await open();
    try {
        problems.push(...spike.checkSurfaceSizes(), ...spike.takeErrors());
    } catch (error) {
        problems.push(`surface sizes: ${error}`);
    }
    const destroyed = await open();
    destroyed.destroy();
    try {
        destroyed.present('sprites');
    } catch (error) {
        // A panic in WASM surfaces as a RuntimeError.
        if (error instanceof WebAssembly.RuntimeError) problems.push(`present without a device: ${error}`);
    }
    return problems;
}

/** Renders in Chrome and returns the offscreen captures and the content of the canvas. */
async function chrome(port, build, { backend, screenshot, ...options }) {
    return withChrome(options, async (browser) => {
        const page = await browser.open(`http://localhost:${port}/index.html`);
        const { device, scenes } = await page.call(
            async (build, backend) => {
                const module = await load(build);
                globalThis.canvas = newCanvas();
                globalThis.spike = await module.Spike.create(canvas, backend);
                return { device: spike.info(), scenes: module.sceneNames() };
            },
            build,
            backend,
        );
        const pictures = {};
        const canvas = {};
        const decode = ({ pixels, ...rest }) => ({ ...rest, pixels: new Uint8Array(Buffer.from(pixels, 'base64')) });
        for (const scene of scenes) {
            pictures[scene] = decode(await page.call((scene) => capture(spike, scene), scene));
            canvas[scene] = decode(await page.call((scene) => present(spike, canvas, scene), scene));
        }
        await page.call((scene) => void present(spike, canvas, scene), 'sprites');
        await writeFile(screenshot, await page.screenshot());
        const messages = [...page.messages];
        const surfaceProblems = await page.call(checkSurface, build, backend);
        return { version: await browser.version(), device, pictures, canvas, messages, surfaceProblems };
    });
}

export async function render(build, results) {
    const failures = [];
    const runs = { 'metal offscreen': await metal('offscreen', join(results, 'metal')) };
    runs['metal window'] = await metal('window', join(results, 'metal-window'));
    await withServer(async (port) => {
        for (const [name, options] of Object.entries(BROWSER_RUNS)) {
            if (!WINDOWS.includes(options.headless ?? true)) continue;
            const screenshot = join(results, `${name.replaceAll(' ', '-')}-page.png`);
            runs[name] = await chrome(port, build, { ...options, screenshot });
        }
    });

    const reference = runs['metal offscreen'].pictures;
    const comparisons = [];
    const add = (scene, a, b, left, right) => {
        const straight = compare(left, right);
        const held = compare(premultiply(left), premultiply(right));
        comparisons.push({ scene, a, b, ...straight, premultipliedMax: held.max });
        if (straight.above2 > 0 && !a.startsWith(SOFTWARE)) {
            failures.push(`${a}, ${scene}: ${straight.above2} pixels differ by more than 2`);
        }
    };
    for (const [name, { device, pictures, canvas = {}, messages = [], surfaceProblems }] of Object.entries(runs)) {
        console.log(`${name}: ${device.backend} on ${device.adapter}`);
        const directory = join(results, name.replaceAll(' ', '-'));
        await mkdir(directory, { recursive: true });
        for (const [scene, picture] of Object.entries(pictures)) {
            const { width, height, pixels, drawCalls, browserDrawCalls, problems, errors } = picture;
            if (width) await writeFile(join(directory, `${scene}.png`), encodePng(+width, +height, pixels));
            if (problems) failures.push(`${name}, ${scene}: ${problems}`);
            if (errors) failures.push(`${name}, ${scene}: ${errors}`);
            if (browserDrawCalls !== undefined && browserDrawCalls !== +drawCalls) {
                failures.push(`${name}, ${scene}: ${browserDrawCalls} draw calls reached the browser, not ${drawCalls}`);
            }
            if (pictures !== reference) add(scene, name, 'metal offscreen', pixels, reference[scene].pixels);
        }
        for (const [scene, { pixels, errors }] of Object.entries(canvas)) {
            if (errors) failures.push(`${name}, canvas ${scene}: ${errors}`);
            add(scene, `${name} canvas`, 'its offscreen capture', pixels, pictures[scene].pixels);
        }
        failures.push(...[...messages, ...surfaceProblems].map((message) => `${name}: ${message}`));
    }
    for (const mode of WINDOWS.map((headless) => (headless ? 'headless' : 'headed'))) {
        for (const [scene, { pixels }] of Object.entries(runs[`chrome webgl ${mode}`].pictures)) {
            const webgpu = `chrome webgpu ${mode}`;
            add(scene, `chrome webgl ${mode}`, webgpu, pixels, runs[webgpu].pictures[scene].pixels);
        }
    }

    console.table(
        comparisons.map(({ a, b, scene, max, premultipliedMax, different, above2, total }) => ({
            a,
            b,
            scene,
            'max RGBA': max.join(' '),
            'max premultiplied': premultipliedMax.join(' '),
            'pixels': `${different} / ${total}`,
            'pixels > 2': above2,
        })),
    );
    const devices = Object.fromEntries(
        Object.entries(runs).map(([name, { version, device }]) => [name, { version, ...device }]),
    );
    const drawCalls = Object.fromEntries(
        Object.entries(runs).map(([name, { pictures }]) => [
            name,
            Object.fromEntries(Object.entries(pictures).map(([scene, picture]) => [scene, +picture.drawCalls])),
        ]),
    );
    return { data: { devices, drawCalls, comparisons }, failures };
}
