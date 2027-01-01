// How pictures and the geometry behind them travel from those who draw them to those who compare them. The pages use this
// file as well, and examples/compare.rs writes the same.

/**
 * @typedef {object} Shot
 * @property {number} width
 * @property {number} height
 * @property {(number[] | null)[]} bones - y-down affine transforms, null for inactive bones
 * @property {number[]} order - all slots in draw order
 * @property {(string | null)[]} attachments - names in setup slot order
 * @property {Slot[]} slots - what is drawn, back to front
 * @property {Uint8ClampedArray} pixels - RGBA, not premultiplied
 * @property {Float32Array} points - x, y, u and v of all vertices of all slots
 * @property {object} [maskTrace] - only when the first official draw used a stale slot mask
 * @property {Uint8ClampedArray} [firstPixels] - pixels before that mask acquired its parent's transform
 *
 * @typedef {object} Slot
 * @property {number} slot - its index in the skeleton
 * @property {number} page - atlas page index
 * @property {string} blend
 * @property {number[]} color - RGBA from 0 to 1, not premultiplied
 * @property {number[] | null} dark - RGB, if it has a second color
 * @property {number} vertices - their number
 * @property {number} indices - their number
 * @property {boolean} [clipped] - whether the official runtime clipped this slot
 * @property {boolean} [region] - whether the official attachment is a rectangular region
 * @property {number[]} triangles - local indices in draw order
 * @property {number} area - of all triangles together
 */

/** Joins shots: for each the length of its description, the description as JSON, the pixels and the points. */
export function packShots(shots) {
    const parts = shots.flatMap(({ pixels, points, firstPixels, ...description }) => {
        const text = new TextEncoder().encode(JSON.stringify(description));
        const length = new Uint8Array(4);
        new DataView(length.buffer).setUint32(0, text.length, true);
        const parts = [length, text, pixels, new Uint8Array(points.buffer, points.byteOffset, points.byteLength)];
        if (description.maskTrace) {
            if (firstPixels?.length !== pixels.length) throw new Error('missing original mask picture');
            parts.push(firstPixels);
        }
        return parts;
    });
    return new Blob(parts);
}

/** The area of triangles whose vertices have four numbers each, beginning with x and y. */
export function areaOf(points, indices) {
    let area = 0;
    for (let i = 0; i < indices.length; i += 3) {
        const [a, b, c] = [0, 1, 2].map((corner) => indices[i + corner] * 4);
        const [x, y] = [points[a], points[a + 1]];
        area += Math.abs((points[b] - x) * (points[c + 1] - y) - (points[c] - x) * (points[b + 1] - y)) / 2;
    }
    return area;
}

/** @returns {Shot[]} */
export function unpackShots(bytes) {
    const shots = [];
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
    // Copies, since numbers have to be aligned.
    const take = (from, length) => {
        if (from + length > bytes.length) throw new Error('incomplete shot');
        return Uint8Array.from(bytes.subarray(from, from + length));
    };
    for (let at = 0; at < bytes.length; ) {
        const length = view.getUint32(at, true);
        const description = JSON.parse(new TextDecoder().decode(take(at + 4, length)));
        at += 4 + length;
        const { width, height, slots } = description;
        const pixels = new Uint8ClampedArray(take(at, width * height * 4).buffer);
        at += pixels.length;
        const count = slots.reduce((sum, { vertices }) => sum + vertices, 0) * 4;
        const points = new Float32Array(take(at, count * 4).buffer);
        at += count * 4;
        const shot = { ...description, pixels, points };
        if (description.maskTrace) {
            shot.firstPixels = new Uint8ClampedArray(take(at, pixels.length).buffer);
            at += pixels.length;
        }
        shots.push(shot);
    }
    return shots;
}
