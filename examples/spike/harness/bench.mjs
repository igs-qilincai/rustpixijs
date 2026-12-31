// Measures the CPU time of the renderer and the time per frame, for up to 100,000 sprites on every backend.
import { runDesktop } from './build.mjs';
import { withChrome } from './chrome.mjs';
import { withServer } from './server.mjs';

const SPRITES = 100_000;
const FRAMES = 200;
const WARM_UP = 10;
const FAST_FRAMES = 60;

/** Runs in the page. */
async function measure(build, backend, index, sprites, frames, warmUp, fastFrames) {
    const module = await load(build);
    const canvas = newCanvas();
    const spike = await module.Spike.create(canvas, backend);
    const run = module.BenchRun.create(index, sprites);
    const timed = () => {
        const start = performance.now();
        const stats = run.render(spike);
        return [performance.now() - start, stats];
    };
    const [first] = timed();
    const times = [];
    let stats;
    for (let frame = 0; frame < frames + warmUp; frame++) {
        await new Promise(requestAnimationFrame);
        run.change();
        const [time, result] = timed();
        stats = result;
        if (frame >= warmUp) times.push(time);
    }

    // As fast as possible, but never more than two frames ahead of the GPU.
    await finished(canvas, backend);
    const underWay = [];
    const start = performance.now();
    for (let frame = 0; frame < fastFrames; frame++) {
        run.change();
        run.render(spike);
        underWay.push(finished(canvas, backend));
        if (underWay.length > 2) await underWay.shift();
    }
    await Promise.all(underWay);
    const whole = (performance.now() - start) / fastFrames;

    times.sort((a, b) => a - b);
    const at = (part) => times[Math.floor((times.length * part) / 100)];
    const errors = spike.takeErrors();
    if (errors.length > 0) throw new Error(errors.join('; '));
    spike.destroy();
    return { shown: run.sprites, first, median: at(50), p95: at(95), whole, stats: [...stats] };
}

export async function bench(build) {
    const rows = [];
    const desktop = await runDesktop('bench', `${SPRITES}`, `${FRAMES}`);
    const cases = desktop.filter((line) => line.case);
    for (const line of cases) {
        rows.push({
            case: line.case,
            backend: desktop[0].backend,
            sprites: +line.sprites,
            'first ms': +line.firstMs,
            'median ms': +line.medianMs,
            'p95 ms': +line.p95Ms,
            'frame ms': +line.frameMs,
            'draw calls': +line.drawCalls,
            'buffer writes': +line.bufferUploads,
            'uploaded bytes': +line.uploadedBytes,
        });
    }
    await withServer(async (port) => {
        for (const backend of ['webgpu', 'webgl']) {
            // The rate of the display must not matter.
            const flags = ['--disable-frame-rate-limit', '--disable-gpu-vsync'];
            await withChrome({ flags }, async (browser) => {
                for (const [index, line] of cases.entries()) {
                    const page = await browser.open(`http://localhost:${port}/index.html`);
                    const { shown, first, median, p95, whole, stats } = await page.call(
                        measure, build, backend, index, SPRITES, FRAMES, WARM_UP, FAST_FRAMES,
                    );
                    const [drawCalls, writes, bytes] = stats;
                    rows.push({
                        case: line.case,
                        backend,
                        sprites: shown,
                        'first ms': +first.toFixed(2),
                        'median ms': +median.toFixed(3),
                        'p95 ms': +p95.toFixed(3),
                        'frame ms': +whole.toFixed(3),
                        'draw calls': drawCalls,
                        'buffer writes': writes,
                        'uploaded bytes': bytes,
                    });
                    await page.close();
                }
            });
        }
    });
    console.table(rows);
    const failures = rows
        .filter((row) => row.case.startsWith('static') && row['buffer writes'] > 0)
        .map((row) => `${row.backend}, ${row.case}: ${row['uploaded bytes']} bytes were uploaded`);
    return { data: rows, failures };
}
