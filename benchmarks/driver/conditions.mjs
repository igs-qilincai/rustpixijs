// What could disturb a measurement: other programs, heat, power and a locked screen. Only macOS is asked for now.

import { execFile, execFileSync, spawn } from 'node:child_process';
import { loadavg } from 'node:os';
import { promisify } from 'node:util';

/** What all other programs together may use: percent of one core, and percent of the time of the GPU. */
export const LIMITS = { cpu: 250, gpu: 5 };
/** The same before a formal run begins. Lower, because it goes up and down by so much while nothing special happens. */
export const START_LIMITS = { cpu: 150, gpu: 2 };
/** They disturb even if they use little of the processor. */
const COMPILERS = /rustc|cargo|clang|wasm-opt|rust-lld/;
/**
 * Puts the windows of all programs on the screen, also ours, and nobody tells for whom. So what it uses of the GPU is noted
 * apart, and does not count while we have a window. Otherwise browsers would be refused for it, but never the desktop.
 */
const WINDOW_SERVER = 'WindowServer';
const THERMAL_STATES = ['nominal', 'fair', 'serious', 'critical'];

const isMac = process.platform === 'darwin';
const pause = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

async function ask(program, args) {
    try {
        return (await promisify(execFile)(program, args, { timeout: 10_000, maxBuffer: 2 ** 26 })).stdout;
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
    const [, group, use, command] = line.match(/^\d+[*+-]?\s+(\d+)[*+-]?\s+([\d.]+)\s+(.*)$/) ?? [];
    return group && { group, use: Number(use), command: command.trim() };
}

/**
 * Nanoseconds of the GPU that programs have used so far, by their connections to its driver, from what `ioreg` prints.
 * `undefined` if this driver does not say it.
 */
export function parseGpuTimes(text) {
    if (!text.includes('"AppUsage"')) return undefined;
    const times = new Map();
    for (const node of text.split('+-o ')) {
        const [, pid, command] = node.match(/"IOUserClientCreator" = "pid (\d+), (.*)"/) ?? [];
        const id = node.match(/\bid (0x[\da-f]+)/)?.[1];
        if (!pid || !id) continue;
        const parts = [...node.matchAll(/"accumulatedGPUTime"=(\d+)/g)];
        times.set(id, { pid, command, time: parts.reduce((sum, [, time]) => sum + Number(time), 0) });
    }
    return times;
}

/**
 * What programs have used of the GPU between two looks, in percent of `ms`, for each of their connections.
 *
 * @param before, after - from `parseGpuTimes`. Connections whose process is not in `groups` are taken out of `after`,
 *     so that the next look counts them, when it is known whose they are
 * @param groups - the process groups by process
 */
export function gpuUseBetween(before, after, ms, groups) {
    for (const [id, { pid }] of after) if (!groups.has(pid)) after.delete(id);
    return [...after].map(([id, { pid, command, time }]) => {
        const use = ((time - (before.get(id)?.time ?? 0)) / 1e6 / ms) * 100;
        return { group: groups.get(pid), use: Math.max(0, use), command };
    });
}

const totalOf = (programs) => programs.reduce((sum, { use }) => sum + use, 0);

/** Whether these processes, without our own, disturb a measurement. */
export function isBusy(others, limit = LIMITS.cpu) {
    return totalOf(others) > limit || others.some(({ command, use }) => COMPILERS.test(command) && use > 5);
}

export const isGpuBusy = (others, limit = LIMITS.gpu) => totalOf(others) > limit;

/** One look at what others do with `cpu` or `gpu`, where `windows` is the part of the window server if it is apart. */
export function lookAt(resource, time, others) {
    const isApart = ({ command }) => resource === 'gpu' && command === WINDOW_SERVER;
    const programs = others.filter((program) => !isApart(program));
    const isTooMuch = resource === 'cpu' ? isBusy(programs) : isGpuBusy(programs);
    const windows = resource === 'gpu' ? totalOf(others.filter(isApart)) : undefined;
    return { time, total: totalOf(programs), windows, isBusy: isTooMuch, programs, others };
}

/**
 * What others used in the looks since then: the mean and the most, whether it was too much, and the same for the window
 * server in `windows`. `undefined` if nothing is known.
 */
export function useSince(looks, start) {
    const seen = looks?.filter(({ time }) => time >= start) ?? [];
    if (seen.length === 0) return undefined;
    const round = (value) => Math.round(value * 10) / 10;
    const meanAndMost = (uses) => ({
        mean: round(uses.reduce((sum, use) => sum + use, 0) / uses.length),
        most: round(Math.max(...uses)),
    });
    const windows = seen[0].windows === undefined ? undefined : meanAndMost(seen.map((look) => look.windows));
    return { ...meanAndMost(seen.map(({ total }) => total)), isBusy: seen.some((look) => look.isBusy), windows };
}

/** Means over some looks at one resource, each with `programs`. The largest programs come first. */
export function usual(looks) {
    const uses = new Map();
    for (const { programs } of looks) {
        for (const { command, use } of programs) uses.set(command, (uses.get(command) ?? 0) + use / looks.length);
    }
    const programs = [...uses].map(([command, use]) => ({ command, use })).sort((a, b) => b.use - a.use);
    return { total: totalOf(programs), programs };
}

/** Why a formal run cannot begin. `cpu` and `gpu` are from `usual`, and `gpu` is `undefined` if nothing is known. */
export function startProblemsOf({ cpu, gpu }) {
    const problems = [];
    const describe = ({ total, programs }, of) => {
        const largest = programs.slice(0, 5).filter(({ use }) => use >= 0.5).map(({ command, use }) => `${command} ${use.toFixed(0)} %`);
        return `${total.toFixed(0)} % ${of} (${largest.join(', ')})`;
    };
    if (isBusy(cpu.programs, START_LIMITS.cpu)) {
        problems.push(`other programs use ${describe(cpu, 'of a core')}, and it has to be less than ${START_LIMITS.cpu} %, without compilers`);
    }
    if (gpu && isGpuBusy(gpu.programs, START_LIMITS.gpu)) {
        problems.push(`other programs use ${describe(gpu, 'of the GPU')}, and it has to be less than ${START_LIMITS.gpu} %`);
    }
    return problems;
}

/** Keeps an eye on what other programs do with the processor and the GPU, one look per second. */
export class Watcher {
    #top;
    /** What `lookAt` returns, by resource. `undefined` if nothing is known. */
    #looks = { cpu: [], gpu: [] };
    #isOff;
    #own;

    /**
     * @param isOff - nothing counts as disturbing. For trying things out
     * @param own - the process group that is not one of the others
     */
    constructor({ isOff = false, own } = {}) {
        this.#isOff = isOff || !isMac;
        if (this.#isOff) return;
        this.#own = own ?? execFileSync('ps', ['-o', 'pgid=', '-p', `${process.pid}`]).toString().trim();
        this.#watchProcessor();
        this.#watchGpu();
    }

    #add(resource, time, all) {
        const others = all.filter(({ group, command }) => group !== this.#own && !command.startsWith('top'));
        this.#looks[resource].push(lookAt(resource, time, others));
    }

    #watchProcessor() {
        let [rest, current, isFirst] = ['', undefined, true];
        const args = ['-l', '0', '-s', '1', '-n', '40', '-o', 'cpu', '-stats', 'pid,pgrp,cpu,command'];
        this.#top = spawn('top', args, { stdio: ['ignore', 'pipe', 'ignore'] });
        this.#top.on('error', () => (this.#isOff = true));
        this.#top.stdout.on('data', (data) => {
            const lines = (rest + data).split('\n');
            rest = lines.pop();
            for (const line of lines) {
                if (line.startsWith('Processes:')) {
                    // At first, it says 0 % for everything.
                    if (current && !isFirst) this.#add('cpu', current.time, current.programs);
                    if (current) isFirst = false;
                    current = { time: Date.now(), programs: [] };
                }
                const program = parseTop(line);
                if (program) current?.programs.push(program);
            }
        });
    }

    /** How busy the GPU is says nothing, because we are what keeps it busy. So this asks who has used it. */
    async #watchGpu() {
        let [before, last, known] = [undefined, 0, new Map()];
        while (!this.#isOff) {
            const now = performance.now();
            const [processes, clients] = await Promise.all([
                ask('ps', ['-axo', 'pid=,pgid=']),
                ask('ioreg', ['-r', '-c', 'IOAccelerator', '-l', '-w0']),
            ]);
            const after = parseGpuTimes(clients);
            if (!after && !before) {
                this.#looks.gpu = undefined;
                return;
            }
            // If there was an answer before, this one has only failed. The next look counts what was used since the last.
            if (after) {
                const groups = new Map(processes.trim().split('\n').map((line) => line.trim().split(/\s+/)));
                // One of them may have ended in the meantime.
                const all = new Map([...known, ...groups]);
                if (before) this.#add('gpu', Date.now(), gpuUseBetween(before, after, now - last, all));
                [before, last, known] = [after, now, groups];
            }
            await new Promise((resolve) => setTimeout(resolve, 1000).unref());
        }
    }

    /** See `readConditions`. */
    conditions() {
        return readConditions();
    }

    /**
     * What others use over some seconds, see `startProblemsOf`. `undefined` if nothing is known. We have no window yet, so
     * the window server counts as well.
     */
    async usual(seconds = 10) {
        if (this.#isOff) return undefined;
        const start = Date.now();
        await pause((seconds + 1) * 1000);
        const of = (looks) => looks && usual(looks.filter(({ time }) => time > start).map(({ others }) => ({ programs: others })));
        return { cpu: of(this.#looks.cpu), gpu: of(this.#looks.gpu) };
    }

    /**
     * Waits until the last two looks found nothing.
     *
     * @param onWait - gets the names of the largest programs. They tell about the user, so they may not be stored
     */
    async quiet(onWait) {
        const last = () => Object.values(this.#looks).filter(Boolean).map((looks) => looks.slice(-2));
        const isQuiet = (two) => two.length === 2 && Date.now() - two[1].time < 2500 && !two.some((look) => look.isBusy);
        let hasWaited = false;
        while (!this.#isOff && !last().every(isQuiet)) {
            const busy = last().filter((two) => two.length === 2 && two.some((look) => look.isBusy));
            if (!hasWaited && busy.length > 0) {
                onWait?.(busy.flatMap((two) => usual(two).programs.slice(0, 3).map(({ command }) => command)));
                hasWaited = true;
            }
            await pause(300);
        }
    }

    /** What others used since then, in percent of one core and of the time of the GPU, see `useSince`. */
    async since(start) {
        if (this.#isOff) return undefined;
        await pause(1100);
        return { cpu: useSince(this.#looks.cpu, start), gpu: useSince(this.#looks.gpu, start) };
    }

    close() {
        this.#isOff = true;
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
