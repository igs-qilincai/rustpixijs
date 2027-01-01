// Notices when other programs disturb a measurement. Only macOS has this kind of `top`, elsewhere nothing is noticed.
import { execFileSync, spawn } from 'node:child_process';
import { setTimeout as sleep } from 'node:timers/promises';

/** Percent of one core that all other programs together may use, or `none` to measure at once. */
const LIMIT = process.env.QUIET_LIMIT ?? '250';
/** They disturb even if they use little. */
const COMPILERS = /rustc|cargo|clang|wasm-opt|rust-lld/;

export async function withQuiet(use) {
    if (process.platform !== 'darwin' || LIMIT === 'none') return use((measure) => measure());
    const own = execFileSync('ps', ['-o', 'pgid=', '-p', `${process.pid}`]).toString().trim();
    const samples = [];
    let current;
    let rest = '';
    const top = spawn('top', ['-l', '0', '-s', '1', '-n', '40', '-o', 'cpu', '-stats', 'pid,pgrp,cpu,command']);
    top.stdout.on('data', (data) => {
        const lines = (rest + data).split('\n');
        rest = lines.pop();
        for (const line of lines) {
            if (line.startsWith('Processes:')) {
                if (current) samples.push(current);
                current = { time: Date.now(), total: 0, isBusy: false };
            }
            const [, group, cpu, command] = line.match(/^\d+[*+-]?\s+(\d+)[*+-]?\s+([\d.]+)\s+(.*)$/) ?? [];
            if (!current || !group || group === own || command.startsWith('top')) continue;
            current.total += Number(cpu);
            current.isBusy ||= current.total > Number(LIMIT) || (COMPILERS.test(command) && Number(cpu) > 5);
        }
    });
    const isQuiet = () => {
        const last = samples.slice(-2);
        return last.length === 2 && Date.now() - last[1].time < 2500 && !last.some((sample) => sample.isBusy);
    };
    try {
        return await use(async (measure) => {
            for (;;) {
                while (!isQuiet()) await sleep(300);
                const start = Date.now();
                const result = await measure();
                await sleep(1100);
                if (!samples.some((sample) => sample.time >= start && sample.isBusy)) return result;
            }
        });
    } finally {
        top.kill();
    }
}
