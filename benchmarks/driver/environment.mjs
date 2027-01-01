// What a report says about how it was measured, without telling whose machine it was.

import { execFileSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { cpus, totalmem } from 'node:os';
import { join } from 'node:path';

import { runOrThrow } from '../../tests/visual/driver/tools.mjs';
import { WASM_OPT } from './build.mjs';
import { ROOT } from './paths.mjs';

function ask(program, ...args) {
    try {
        return execFileSync(program, args, { cwd: ROOT, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
    } catch {
        return undefined;
    }
}

export async function readEnvironment() {
    const isMac = process.platform === 'darwin';
    const displays = (isMac && ask('system_profiler', 'SPDisplaysDataType')) || '';
    const manifest = readFileSync(join(ROOT, 'Cargo.toml'), 'utf8');
    return {
        processor: cpus()[0]?.model,
        cores: cpus().length,
        gpuCores: Number(displays.match(/Total Number of Cores: (\d+)/)?.[1]) || undefined,
        memoryGb: Math.round(totalmem() / 1024 ** 3),
        system: isMac ? `macOS ${ask('sw_vers', '-productVersion')}` : process.platform,
        displays: [...displays.matchAll(/UI Looks like: (.+)/g)].map(([, text]) => text),
        node: process.version,
        rustc: (await runOrThrow('rustc', ['--version'], { capture: true })).trim(),
        commit: ask('git', 'rev-parse', 'HEAD'),
        hasChanges: Boolean(ask('git', 'status', '--porcelain')),
        build: {
            profile: manifest.match(/\[profile\.wasm-size\][\s\S]*?\n\n(?=# Dep|\[workspace|$)/)?.[0].trim(),
            wasmOpt: WASM_OPT.join(' '),
        },
    };
}
