// Measures the download size of each build and what it consists of.
import { readFile, readdir } from 'node:fs/promises';
import { join } from 'node:path';
import { brotliCompressSync, constants, gzipSync } from 'node:zlib';

import { VARIANTS, WASM_OPT_LEVEL, buildWeb } from './build.mjs';

const GZIP_LIMIT = 3_000_000;

const gzip = (data) => gzipSync(data, { level: 9 }).length;
const brotli = (data) =>
    brotliCompressSync(data, { params: { [constants.BROTLI_PARAM_SIZE_HINT]: data.length } }).length;

/** The code of `wasm-bindgen` and the files of the crates that it copies. */
async function readScripts(directory) {
    const files = await readdir(directory, { recursive: true });
    return Buffer.concat(
        await Promise.all(files.filter((file) => file.endsWith('.js')).sort().map((file) => readFile(join(directory, file)))),
    );
}

async function measure(variant, optLevel) {
    const { bindgen, optimized, directory } = await buildWeb(variant, { optLevel });
    const [before, wasm, js] = await Promise.all([readFile(bindgen), readFile(optimized), readScripts(directory)]);
    return {
        variant,
        optLevel,
        'wasm-bindgen': before.length,
        'wasm-opt': wasm.length,
        'wasm gzip': gzip(wasm),
        'wasm brotli': brotli(wasm),
        'js': js.length,
        'js gzip': gzip(js),
        'js brotli': brotli(js),
        'total gzip': gzip(wasm) + gzip(js),
        'total brotli': brotli(wasm) + brotli(js),
    };
}

/** Yields the sections of a WASM file, and reads the integers and strings in them. */
class Reader {
    constructor(bytes, offset = 0, end = bytes.length) {
        Object.assign(this, { bytes, offset, end });
    }

    integer() {
        let result = 0;
        for (let shift = 0; ; shift += 7) {
            const byte = this.bytes[this.offset++];
            result += (byte & 0x7f) * 2 ** shift;
            if (byte < 0x80) return result;
        }
    }

    string() {
        const length = this.integer();
        this.offset += length;
        return this.bytes.toString('utf8', this.offset - length, this.offset);
    }

    *blocks() {
        while (this.offset < this.end) {
            const id = this.bytes[this.offset++];
            const size = this.integer();
            yield { id, size, content: new Reader(this.bytes, this.offset, this.offset + size) };
            this.offset += size;
        }
    }
}

const SECTION = { custom: 0, import: 2, code: 10, data: 11 };
const FUNCTION_NAMES = 1;

/** Attributes code to crates by function name, and naga and the wgpu crates to their modules. */
function breakDown(bytes) {
    let imports = 0;
    let data = 0;
    const bodies = [];
    const names = new Map();
    for (const { id, size, content } of new Reader(bytes, 8).blocks()) {
        if (id === SECTION.import) {
            for (let count = content.integer(); count > 0; count--) {
                content.string();
                content.string();
                const kind = content.bytes[content.offset++];
                if (kind !== 0) throw new Error('only functions are expected to be imported');
                content.integer();
                imports++;
            }
        } else if (id === SECTION.code) {
            for (let count = content.integer(); count > 0; count--) {
                const length = content.integer();
                bodies.push(length);
                content.offset += length;
            }
        } else if (id === SECTION.data) {
            data = size;
        } else if (id === SECTION.custom && content.string() === 'name') {
            for (const { id, content: block } of content.blocks()) {
                if (id !== FUNCTION_NAMES) continue;
                for (let count = block.integer(); count > 0; count--) names.set(block.integer(), block.string());
            }
        }
    }
    const groups = { 'static data': data };
    bodies.forEach((length, index) => {
        const group = origin(names.get(imports + index) ?? '');
        groups[group] = (groups[group] ?? 0) + length;
    });
    return Object.entries(groups).sort(([, a], [, b]) => b - a);
}

const STANDARD = new Set(['core', 'alloc', 'std', 'hashbrown', 'compiler_builtins', 'dlmalloc']);
const DETAILED = new Set(['naga', 'wgpu', 'wgpu_core', 'wgpu_hal']);

/** A generic function of the standard library counts towards the crate it is instantiated for. */
function origin(name) {
    const paths = name.replaceAll(/\[[0-9a-f]+\]/g, '').matchAll(/(?<![\w:])([a-z]\w*)::(?:(\w+)::)?/g);
    for (const [, crate, module] of paths) {
        if (STANDARD.has(crate)) continue;
        return DETAILED.has(crate) && module ? `${crate}::${module}` : crate;
    }
    return 'standard library and unnamed';
}

export async function size() {
    const rows = [];
    for (const variant of Object.keys(VARIANTS)) rows.push(await measure(variant, 'z'));
    for (const optLevel of Object.keys(WASM_OPT_LEVEL).filter((level) => level !== 'z')) {
        for (const variant of Object.keys(VARIANTS)) rows.push(await measure(variant, optLevel));
    }
    console.table(rows);

    const breakdown = {};
    for (const variant of Object.keys(VARIANTS)) {
        const { optimized } = await buildWeb(variant, { names: true });
        breakdown[variant] = Object.fromEntries(breakDown(await readFile(optimized)));
    }
    const groups = Object.keys(breakdown.both);
    console.table(
        Object.fromEntries(
            groups
                .slice(0, 30)
                .map((group) => [group, Object.fromEntries(Object.keys(VARIANTS).map((v) => [v, breakdown[v][group] ?? 0]))]),
        ),
    );

    const failures = rows
        .filter((row) => row['wasm gzip'] > GZIP_LIMIT)
        .map(({ variant, optLevel }) => `${variant} at opt-level ${optLevel} exceeds 3 MB after gzip`);
    return { data: { sizes: rows, breakdown }, failures };
}
