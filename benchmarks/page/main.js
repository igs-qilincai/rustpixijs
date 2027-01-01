// Measures one job, which is JSON after the # of the address. The driver waits for `globalThis.benchmark`.
//
//   engine    pixi or rpixi
//   backend   webgpu or webgl2
//   scene, count, params, antialias, files    see scene.json
//   metric    time      how long frames take, on this thread and as a whole
//             draws     what reaches the browser, and what rpixi says about it
//             gpu       how long the GPU takes
//             picture   the last of `steps` frames, which goes to the server
//             memory    `steps` frames, and then the driver finds out what the processes use
//             start     when the first frame is there, from the beginning of the navigation
//   frames, minMs, alone, warmUp    see measure.js
//   processes    the frames that `globalThis.drawRelaxed()` draws afterwards, while the driver watches the processes
//   delayMs   makes every change take so much longer. Shows that a difference is measured as large as it is
//   extraArrayMb, extraWasmMb          more memory, to show that it is found

import { watchDisplay } from './clock.js';
import { Gpu, watchDevices } from './gpu.js';
import { countDraws } from './draws.js';
import { timePasses } from './gpu-time.js';
import { Measurement } from './measure.js';
import { SIZE } from './size.js';

const job = JSON.parse(decodeURIComponent(location.hash.slice(1)));

/** The same for both sides: what an application does before a frame, and then drawing it. */
async function open(canvas, files) {
    const { engine, scene } = job;
    const { open } = await import(`./${engine}.js`);
    const bench = await open(canvas, job, files);
    if (bench.info.scheduledGc !== (job.metric === 'picture')) {
        throw new Error('unexpected resource collection schedule');
    }
    // Input that arrives as DOM events is the same for both.
    const input = job.params?.input && (await import(`/scenes/${scene}/input.js`)).create(canvas, job);
    const delayMs = job.delayMs ?? 0;
    if (!input && !delayMs) return bench;
    return {
        ...bench,
        change(step) {
            input?.(step);
            bench.change(step);
            const start = performance.now();
            while (performance.now() - start < delayMs);
        },
    };
}

async function run() {
    const draws = job.metric === 'draws' && countDraws();
    const passes = job.metric === 'gpu' && timePasses();
    watchDevices(passes ? ['timestamp-query'] : []);
    const canvas = document.createElement('canvas');
    [canvas.width, canvas.height] = SIZE;
    document.body.append(canvas);

    const files = {};
    for (const name of job.files ?? []) {
        const response = await fetch(`/files/${job.scene}/${name}`);
        if (!response.ok) throw new Error(`there is no file ${name}`);
        files[name] = new Uint8Array(await response.arrayBuffer());
    }
    const bench = await open(canvas, files);
    const gpu = new Gpu(canvas, job.backend);
    const measurement = new Measurement(bench, gpu);
    const metrics = {
        time: () => measurement.time(job),
        gpu: () => measurement.gpuTime(job, passes),
        draws: async () => {
            const counts = [];
            for (let frame = 0; frame < job.frames; frame++) {
                draws.reset();
                bench.drawCalls?.(); // Starts counting again as well.
                await measurement.frame();
                counts.push({ ...draws.counts, stats: bench.drawCalls?.() });
            }
            return { counts };
        },
        picture: async () => {
            await measurement.frames(job.steps);
            const pixels = await bench.read();
            const { ok } = await fetch('/upload/picture', { method: 'POST', body: pixels });
            if (!ok) throw new Error('the picture was not uploaded');
            return { width: SIZE[0], height: SIZE[1], blocks: bench.blocks() };
        },
        memory: async () => {
            await measurement.frames(job.steps);
            // Shows whether the driver finds both kinds of memory.
            const megabyte = 1024 ** 2;
            globalThis.extra = {
                array: new Uint8Array((job.extraArrayMb ?? 0) * megabyte).fill(1),
                wasm: new WebAssembly.Memory({ initial: (job.extraWasmMb ?? 0) * 16 }),
            };
            new Uint8Array(globalThis.extra.wasm.buffer).fill(1);
            return {};
        },
        start: async () => {
            await measurement.frame();
            const firstFrameMs = performance.now();
            await measurement.finish();
            return { firstFrameMs, firstFinishedMs: performance.now() };
        },
    };
    const isTimed = ['time', 'gpu'].includes(job.metric);
    const display = isTimed ? [await watchDisplay()] : undefined;
    const result = await metrics[job.metric]();
    display?.push(await watchDisplay());
    const check = () => {
        const errors = [...gpu.errors(), ...(bench.errors?.() ?? [])];
        if (errors.length > 0) throw new Error(errors.join('; '));
    };
    check();
    globalThis.drawRelaxed = async () => {
        const drawn = await measurement.relaxed(job.processes);
        check();
        return drawn;
    };
    return { ...result, ...bench.info, display, isVisible: document.visibilityState === 'visible' };
}

globalThis.benchmark = run();
globalThis.benchmark.catch(() => {});
