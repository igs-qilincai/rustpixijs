// Comparison and PNG output of RGBA8 pictures.
import { crc32, deflateSync } from 'node:zlib';

/** Largest difference per channel, and the number of pixels that differ at all and by more than 2. */
export function compare(a, b) {
    if (a.length !== b.length) throw new Error('the pictures differ in size');
    const max = [0, 0, 0, 0];
    let different = 0;
    let above2 = 0;
    for (let i = 0; i < a.length; i += 4) {
        let largest = 0;
        for (let channel = 0; channel < 4; channel++) {
            const difference = Math.abs(a[i + channel] - b[i + channel]);
            max[channel] = Math.max(max[channel], difference);
            largest = Math.max(largest, difference);
        }
        if (largest > 0) different++;
        if (largest > 2) above2++;
    }
    return { max, different, above2, total: a.length / 4 };
}

/** Multiplies color by alpha, the form in which the GPU holds the pixels. */
export function premultiply(pixels) {
    return pixels.map((value, i) => (i % 4 === 3 ? value : Math.round((value * pixels[i - (i % 4) + 3]) / 255)));
}

export function encodePng(width, height, pixels) {
    const chunk = (type, data) => {
        const body = Buffer.concat([Buffer.from(type, 'latin1'), data]);
        const length = Buffer.alloc(4);
        length.writeUInt32BE(data.length);
        const checksum = Buffer.alloc(4);
        checksum.writeUInt32BE(crc32(body));
        return Buffer.concat([length, body, checksum]);
    };
    const header = Buffer.alloc(13);
    header.writeUInt32BE(width, 0);
    header.writeUInt32BE(height, 4);
    header.set([8, 6, 0, 0, 0], 8);
    const rows = Buffer.alloc((width * 4 + 1) * height);
    for (let y = 0; y < height; y++) {
        rows.set(pixels.subarray(y * width * 4, (y + 1) * width * 4), y * (width * 4 + 1) + 1);
    }
    return Buffer.concat([
        Buffer.from('\x89PNG\r\n\x1a\n', 'latin1'),
        chunk('IHDR', header),
        chunk('IDAT', deflateSync(rows)),
        chunk('IEND', Buffer.alloc(0)),
    ]);
}
