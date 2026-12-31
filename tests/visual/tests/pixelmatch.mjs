#!/usr/bin/env node
// Writes pixelmatch.json, the results of the original pixelmatch that tests/pixelmatch.rs expects.
//
// usage: node tests/visual/tests/pixelmatch.mjs <pixelmatch 5.3.0 index.js> <upstream checkout> \
//            [<output> [<use every n-th scene>]]
//
// The package is only needed here: `npm pack pixelmatch@5.3.0` and unpack it anywhere.

import { readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { join, resolve } from 'node:path';
import { inflateSync } from 'node:zlib';

const [library, upstream, output, step = '12'] = process.argv.slice(2);
if (!library || !upstream) throw new Error('see the usage at the top of this file');
const require = createRequire(import.meta.url);
const pixelmatch = require(resolve(library));
const { version } = require(join(resolve(library), '../package.json'));
if (version !== '5.3.0') throw new Error(`expected pixelmatch 5.3.0, found ${version}`);

/** Number of different pixels and a hash (FNV-1a) of the difference picture. */
function run(a, b) {
    const diff = new Uint8Array(a.data.length);
    const count = pixelmatch(a.data, b.data, diff, a.width, a.height, { threshold: 0.2 });
    let hash = 0x811c9dc5;
    for (const byte of diff) hash = Math.imul(hash ^ byte, 0x01000193) >>> 0;
    return [count, hash];
}

/** Decodes the kind of PNG upstream stores: 8-bit RGBA without interlacing. */
function decode(path) {
    const file = readFileSync(path);
    const data = [];
    for (let at = 8; at < file.length; at += 12 + file.readUInt32BE(at)) {
        if (file.toString('latin1', at + 4, at + 8) !== 'IDAT') continue;
        data.push(file.subarray(at + 8, at + 8 + file.readUInt32BE(at)));
    }
    const [width, height] = [file.readUInt32BE(16), file.readUInt32BE(20)];
    if (file[24] !== 8 || file[25] !== 6 || file[28] !== 0) throw new Error(`${path}: format`);
    const raw = inflateSync(Buffer.concat(data));
    const stride = width * 4;
    const out = new Uint8Array(stride * height);
    for (let y = 0; y < height; y++) {
        const filter = raw[y * (stride + 1)];
        for (let x = 0; x < stride; x++) {
            const left = x >= 4 ? out[y * stride + x - 4] : 0;
            const up = y > 0 ? out[(y - 1) * stride + x] : 0;
            const corner = x >= 4 && y > 0 ? out[(y - 1) * stride + x - 4] : 0;
            const guess = left + up - corner;
            const [l, u, c] = [left, up, corner].map((value) => Math.abs(guess - value));
            const paeth = l <= u && l <= c ? left : u <= c ? up : corner;
            const predictor = [0, left, up, (left + up) >> 1, paeth][filter];
            out[y * stride + x] = raw[y * (stride + 1) + 1 + x] + predictor;
        }
    }
    return { width, height, data: out };
}

// tests/pixelmatch.rs draws the same pictures.
function noise(seed, x, y) {
    let hash = seed ^ Math.imul(x, 374761393) ^ Math.imul(y, 668265263);
    hash = Math.imul(hash ^ (hash >>> 13), 1274126177);
    return (hash ^ (hash >>> 16)) >>> 0;
}

/** Blocks of random colors with slight noise, every fourth one translucent. */
function pattern(seed, width, height, shift) {
    const data = new Uint8Array(width * height * 4);
    for (let y = 0; y < height; y++) {
        for (let x = 0; x < width; x++) {
            const block = noise(seed, (x + shift) >> 2, y >> 2);
            const grain = noise(seed + 1, x + shift, y) & 7;
            const at = (y * width + x) * 4;
            for (let k = 0; k < 3; k++) data[at + k] = Math.min(255, ((block >>> (8 * k)) & 255) + grain);
            data[at + 3] = (block >>> 24) % 4 === 0 ? block >>> 24 : 255;
        }
    }
    return { width, height, data };
}

const sizes = [[1, 1], [3, 2], [17, 9], [64, 64], [128, 128]];
const patterns = sizes.flatMap(([width, height], index) =>
    [0, 1, 2].map((shift) => {
        const seed = 10 * index + 3;
        const pair = [pattern(seed, width, height, 0), pattern(seed, width, height, shift)];
        return { seed, width, height, shift, result: run(...pair) };
    }),
);

const pictures = join(upstream, 'tests/visual/snapshots');
const suffix = '-scene-ts-webgpu.png';
const names = readdirSync(pictures)
    .filter((name) => name.endsWith(suffix))
    .sort()
    .filter((_, index) => index % Number(step) === 0);
const snapshots = [];
let previous;
for (const left of names) {
    const a = decode(join(pictures, left));
    const others = [left.replace('webgpu', 'webgl2'), ...(previous ? [previous] : [])];
    for (const right of others) {
        let b;
        try {
            b = decode(join(pictures, right));
        } catch (error) {
            if (error.code !== 'ENOENT') throw error;
            continue;
        }
        if (a.width !== b.width || a.height !== b.height) continue;
        snapshots.push({ left, right, result: run(a, b) });
    }
    previous = left;
}

const list = (rows) => `[\n${rows.map((row) => `    ${JSON.stringify(row)}`).join(',\n')}\n  ]`;
const text = `{\n  "patterns": ${list(patterns)},\n  "snapshots": ${list(snapshots)}\n}\n`;
writeFileSync(output ?? new URL('pixelmatch.json', import.meta.url), text);
console.log(`${patterns.length} patterns, ${snapshots.length} pairs of snapshots`);
