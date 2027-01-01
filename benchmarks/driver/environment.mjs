// What a report says about how it was measured, without telling whose machine it was.

import { execFileSync } from 'node:child_process';
import { cpus, totalmem } from 'node:os';

import { readBuild } from './build.mjs';

function ask(program, ...args) {
    try {
        return execFileSync(program, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
    } catch {
        return undefined;
    }
}

export async function readEnvironment() {
    const isMac = process.platform === 'darwin';
    const displays = (isMac && ask('system_profiler', 'SPDisplaysDataType')) || '';
    return {
        processor: cpus()[0]?.model,
        cores: cpus().length,
        gpuCores: Number(displays.match(/Total Number of Cores: (\d+)/)?.[1]) || undefined,
        memoryGb: Math.round(totalmem() / 1024 ** 3),
        system: isMac ? `macOS ${ask('sw_vers', '-productVersion')}` : process.platform,
        displays: [...displays.matchAll(/UI Looks like: (.+)/g)].map(([, text]) => text),
        node: process.version,
        build: await readBuild(),
    };
}
