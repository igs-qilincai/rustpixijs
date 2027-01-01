// What could disturb a measurement: other programs, heat, power and a locked screen. Only macOS is asked for now.

import { execFile, execFileSync, spawn } from 'node:child_process';
import { loadavg } from 'node:os';
import { promisify } from 'node:util';

/** Percent of one core that all other programs together may use. */
const LIMIT = 250;
/** They disturb even if they use little. */
const COMPILERS = /rustc|cargo|clang|wasm-opt|rust-lld/;
const THERMAL_STATES = ['nominal', 'fair', 'serious', 'critical'];

const isMac = process.platform === 'darwin';

async function ask(program, args) {
    try {
        return (await promisify(execFile)(program, args, { timeout: 10_000 })).stdout;
    } catch {
        return '';
    }
}

/** What the system says at this moment. `undefined` is what is not known. */
export async function readConditions() {
    const load = Math.round(loadavg()[0] * 100) / 100;
    if (!isMac) return { load };
    const script = 'ObjC.import("Foundation"); $.NSProcessInfo.processInfo.thermalState';
    const [power, settings, thermal, session] = await Promise.all([
        ask('pmset', ['-g', 'ps']),
        ask('pmset', ['-g']),
        ask('osascript', ['-l', 'JavaScript', '-e', script]),
        ask('ioreg', ['-n', 'Root', '-d1']),
    ]);
    return {
        load,
        isOnPower: power ? power.includes("'AC Power'") : undefined,
        isLowPower: settings ? /lowpowermode\s+1/.test(settings) || /powermode\s+1/.test(settings) : undefined,
        thermal: THERMAL_STATES[thermal.trim()],
        isLocked: session ? /"CGSSessionScreenIsLocked"=Yes/.test(session) : undefined,
    };
}

/** Why a measurement cannot count, from what `readConditions` says. */
export function problemsOf({ isOnPower, isLowPower, thermal, isLocked }, { headless = false } = {}) {
    const problems = [];
    if (isOnPower === false) problems.push('the machine runs on its battery');
    if (isLowPower) problems.push('the machine saves energy');
    if (thermal && thermal !== 'nominal') problems.push(`the machine is hot (${thermal})`);
    if (isLocked && !headless) problems.push('the screen is locked');
    return problems;
}

/** One line of `top`: process group, percent of a core, and name. */
export function parseTop(line) {
    const [, group, cpu, command] = line.match(/^\d+[*+-]?\s+(\d+)[*+-]?\s+([\d.]+)\s+(.*)$/) ?? [];
    return group && { group, cpu: Number(cpu), command: command.trim() };
}

/** Whether these processes, without our own, disturb a measurement. */
export function isBusy(others, limit = LIMIT) {
    const total = others.reduce((sum, { cpu }) => sum + cpu, 0);
    return total > limit || others.some(({ command, cpu }) => COMPILERS.test(command) && cpu > 5);
}

/** Keeps an eye on what other programs do, one look per second. */
export class Watcher {
    #top;
    #samples = [];
    #isOff;

    /** @param isOff - nothing counts as disturbing. For trying things out */
    constructor({ isOff = false } = {}) {
        this.#isOff = isOff || !isMac;
        if (this.#isOff) return;
        const own = execFileSync('ps', ['-o', 'pgid=', '-p', `${process.pid}`]).toString().trim();
        let [rest, current] = ['', undefined];
        const end = () => {
            if (!current) return;
            const total = current.others.reduce((sum, { cpu }) => sum + cpu, 0);
            this.#samples.push({ time: current.time, total, isBusy: isBusy(current.others) });
        };
        const args = ['-l', '0', '-s', '1', '-n', '40', '-o', 'cpu', '-stats', 'pid,pgrp,cpu,command'];
        this.#top = spawn('top', args, { stdio: ['ignore', 'pipe', 'ignore'] });
        this.#top.on('error', () => (this.#isOff = true));
        this.#top.stdout.on('data', (data) => {
            const lines = (rest + data).split('\n');
            rest = lines.pop();
            for (const line of lines) {
                if (line.startsWith('Processes:')) {
                    end();
                    current = { time: Date.now(), others: [] };
                }
                const process = parseTop(line);
                if (process && process.group !== own && !process.command.startsWith('top')) current?.others.push(process);
            }
        });
    }

    /** See `readConditions`. */
    conditions() {
        return readConditions();
    }

    /** Waits until the last two looks found nothing. */
    async quiet(onWait) {
        const isQuiet = () => {
            const last = this.#samples.slice(-2);
            return last.length === 2 && Date.now() - last[1].time < 2500 && !last.some((sample) => sample.isBusy);
        };
        let hasWaited = false;
        while (!this.#isOff && !isQuiet()) {
            if (!hasWaited && this.#samples.length > 2) {
                onWait?.();
                hasWaited = true;
            }
            await new Promise((resolve) => setTimeout(resolve, 300));
        }
    }

    /** The most that others used since then, in percent of one core, and whether that was too much. */
    async since(start) {
        if (this.#isOff) return undefined;
        await new Promise((resolve) => setTimeout(resolve, 1100));
        const samples = this.#samples.filter((sample) => sample.time >= start);
        const mostOthers = Math.round(Math.max(0, ...samples.map((sample) => sample.total)));
        return { mostOthers, isBusy: samples.some((sample) => sample.isBusy) };
    }

    close() {
        this.#top?.kill();
    }
}

/** Keeps the display on until `close()`. The system ends it with this process in any case. */
export function stayAwake() {
    if (!isMac) return { close() {} };
    const child = spawn('caffeinate', ['-d', '-i', '-w', `${process.pid}`], { stdio: 'ignore' });
    child.on('error', () => {});
    return { close: () => child.kill() };
}

/** What a process uses, in bytes. On macOS, this is what Activity Monitor shows, with memory of the GPU. */
export async function memoryOf(pid) {
    if (!isMac) return Number((await ask('ps', ['-o', 'rss=', '-p', `${pid}`])).trim()) * 1024 || undefined;
    const last = (await ask('top', ['-l', '1', '-pid', `${pid}`, '-stats', 'mem'])).trim().split('\n').at(-1);
    return parseSize(last);
}

/**
 * The same when it does not change any more. On macOS, a program of the desktop has 170 MB more for a second or two after
 * it has started.
 */
export async function steadyMemoryOf(pid) {
    const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
    await pause(3000);
    let before = await memoryOf(pid);
    for (let i = 0; i < 5; i++) {
        await pause(1000);
        const now = await memoryOf(pid);
        if (now === undefined || Math.abs(now - before) <= before * 0.05) return now;
        before = now;
    }
    return before;
}

/** Such as `12M` or `1234K+`. */
export function parseSize(text) {
    const [, number, unit] = text.trim().match(/^([\d.]+)([BKMGT])[+-]?$/) ?? [];
    return number && Number(number) * 1024 ** 'BKMGT'.indexOf(unit);
}
