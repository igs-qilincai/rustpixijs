// Shows that what is measured can be trusted: known differences have to be found, and as large as they are.

import { GROUPS, isNative } from './groups.mjs';
import { median } from './stats.mjs';

const DELAY_MS = 2;
const EXTRA_MB = 64;
const PASSES = 3;

const WEB = Object.keys(GROUPS).filter((group) => !isNative(group));

/** @returns the checks, each with `isRight` */
export async function calibrate({ bench, groups, options, log = console.log }) {
    const checks = [];
    const check = (name, group, value, expected, tolerance) => {
        const isRight = Math.abs(value - expected) <= expected * tolerance;
        checks.push({ name, group, value, expected, isRight });
        const text = `${value.toFixed(2)} instead of ${expected}`;
        log(`  ${isRight ? 'right' : 'WRONG'}: ${name}, ${group}: ${text}`);
    };
    const { frames, warmUp } = options;
    /** The median of some passes, in turn for the jobs, so that both see the same conditions. */
    const inTurn = async (group, jobs, valueOf) => {
        const values = jobs.map(() => []);
        for (let pass = 0; pass < PASSES; pass++) {
            for (const [i, job] of jobs.entries()) {
                values[i].push(valueOf(await bench.run(group, { frames, warmUp, steps: 30, ...job })));
            }
        }
        return values.map(median);
    };

    const fill = { scene: 'fill', params: {}, metric: 'time' };
    // Enough for the GPU to always wait for the processor.
    const sprites = { scene: 'sprites', params: { moves: true }, count: 10_000 };
    const time = { ...sprites, metric: 'time' };
    for (const group of groups) {
        const layers = [200, 400].map((count) => ({ ...fill, count }));
        const [once, twice] = await inTurn(group, layers, (result) => result.frameMs);
        check('twice as many pixels take x times as long', group, twice / once, 2, 0.1);

        const delays = [time, { ...time, delayMs: DELAY_MS }];
        const [cpu, laterCpu] = await inTurn(group, delays, (result) => median(result.cpuUs) / 1000);
        check('a delay of 2 ms is x ms of the processor', group, laterCpu - cpu, DELAY_MS, 0.1);
        const [frame, laterFrame] = await inTurn(group, delays, (result) => result.frameMs);
        check('a delay of 2 ms makes frames x ms longer', group, laterFrame - frame, DELAY_MS, 0.1);
    }
    for (const group of groups.filter((group) => ['P-GPU', 'R-GPU'].includes(group))) {
        const layers = [200, 400].map((count) => ({ ...fill, count, metric: 'gpu' }));
        const [once, twice] = await inTurn(group, layers, (result) => median(result.gpuUs));
        check('twice as many pixels take the GPU x times as long', group, twice / once, 2, 0.1);
    }
    for (const group of groups.filter((group) => WEB.includes(group))) {
        for (const kind of ['extraArrayMb', 'extraWasmMb']) {
            const memory = { ...sprites, metric: 'memory' };
            const jobs = [memory, { ...memory, [kind]: EXTRA_MB }];
            const [without, including] = await inTurn(group, jobs, (result) => result.processes.renderer);
            const name = `${EXTRA_MB} MB more are x MB more, ${kind}`;
            check(name, group, (including - without) / 1024 ** 2, EXTRA_MB, 0.15);
        }
    }
    return checks;
}
