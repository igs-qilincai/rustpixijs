// 8-bit RGBA and RGB pictures, which is all that the two sides write.

import { deflateSync, inflateSync, crc32 } from 'node:zlib';

const SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

/** @param pixels - RGBA, not premultiplied */
export function encodePng({ width, height, pixels }) {
    const stride = width * 4;
    const rows = Buffer.alloc((stride + 1) * height);
    for (let y = 0; y < height; y++) rows.set(pixels.subarray(y * stride, (y + 1) * stride), y * (stride + 1) + 1);
    const header = Buffer.alloc(13);
    header.writeUInt32BE(width, 0);
    header.writeUInt32BE(height, 4);
    header.set([8, 6, 0, 0, 0], 8);
    const parts = [['IHDR', header], ['IDAT', deflateSync(rows, { level: 3 })], ['IEND', Buffer.alloc(0)]];
    return Buffer.concat([SIGNATURE, ...parts.map(([type, data]) => chunk(type, data))]);
}

function chunk(type, data) {
    const result = Buffer.alloc(12 + data.length);
    result.writeUInt32BE(data.length, 0);
    result.write(type, 4, 'latin1');
    result.set(data, 8);
    result.writeUInt32BE(crc32(result.subarray(4, 8 + data.length)), 8 + data.length);
    return result;
}

/** Resolves to `{ width, height, pixels }` with RGBA pixels that are not premultiplied. */
export function decodePng(file) {
    if (!file.subarray(0, 8).equals(SIGNATURE)) throw new Error('not a PNG file');
    const data = [];
    let header;
    for (let at = 8; at < file.length; ) {
        const length = file.readUInt32BE(at);
        const type = file.toString('latin1', at + 4, at + 8);
        const body = file.subarray(at + 8, at + 8 + length);
        if (type === 'IHDR') header = body;
        if (type === 'IDAT') data.push(body);
        at += 12 + length;
    }
    if (!header) throw new Error('the PNG file has no header');
    const [width, height] = [header.readUInt32BE(0), header.readUInt32BE(4)];
    const channels = { 2: 3, 6: 4 }[header[9]];
    if (header[8] !== 8 || !channels || header[12] !== 0) throw new Error('only 8-bit RGB and RGBA is supported');
    const rows = inflateSync(Buffer.concat(data));
    const stride = width * channels;
    if (rows.length !== (stride + 1) * height) throw new Error('the PNG file has the wrong length');
    const pixels = new Uint8ClampedArray(width * height * 4);
    let previous = new Uint8Array(stride);
    for (let y = 0; y < height; y++) {
        const filter = rows[y * (stride + 1)];
        const row = rows.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1));
        for (let i = 0; i < stride; i++) {
            const left = i < channels ? 0 : row[i - channels];
            const corner = i < channels ? 0 : previous[i - channels];
            row[i] += [0, left, previous[i], (left + previous[i]) >> 1, paeth(left, previous[i], corner)][filter];
        }
        for (let x = 0; x < width; x++) {
            const to = (y * width + x) * 4;
            for (let c = 0; c < 4; c++) pixels[to + c] = c < channels ? row[x * channels + c] : 255;
        }
        previous = row;
    }
    return { width, height, pixels };
}

function paeth(left, up, corner) {
    const [a, b, c] = [Math.abs(up - corner), Math.abs(left - corner), Math.abs(left + up - 2 * corner)];
    if (a <= b && a <= c) return left;
    return b <= c ? up : corner;
}
