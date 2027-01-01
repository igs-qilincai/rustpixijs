// Decides whether rpixi-spine has computed the same slots as the official runtime.

import { compareClipped } from './clipping.mjs';

const LIMIT = {
    /** In units of the skeleton. */
    position: 0.05,
    uv: 1e-4,
    /** As a share, for slots with more than one unit. */
    area: 1e-3,
    /** Less than what shows in 8 bits. */
    color: 0.5 / 255,
};

/** Compare every bone and slot, even when an image is absent or completely clipped away. */
export function comparePose(reference, candidate) {
    const failures = [];
    let distance = 0;
    for (const key of ['order', 'attachments']) {
        const [a, b] = [reference[key], candidate[key]];
        if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length || a.some((x, i) => x !== b[i])) {
            failures.push(`different ${key}`);
        }
    }
    const { bones: a } = reference;
    const { bones: b } = candidate;
    if (!Array.isArray(a) || !Array.isArray(b) || a.length !== b.length) {
        failures.push('missing bones');
        return { failures, distance };
    }
    for (let i = 0; i < a.length; i++) {
        if (a[i] === null && b[i] === null) continue;
        if (![a[i], b[i]].every((m) => Array.isArray(m) && m.length === 6 && m.every(Number.isFinite))) {
            failures.push(`bone ${i} has a missing or invalid transform`);
            continue;
        }
        const far = Math.max(...a[i].map((value, c) => Math.abs(value - b[i][c])));
        if (far > LIMIT.position) failures.push(`bone ${i} differs by ${far.toFixed(5)}`);
        distance = Math.max(distance, far);
    }
    return { failures, distance };
}

/**
 * @param {import('./shots.mjs').Shot} reference
 * @param {import('./shots.mjs').Shot} candidate
 * @returns {{ failures: string[], distance: number }} the largest distance between two vertices along an axis
 */
export function compareGeometry(reference, candidate) {
    const names = [reference, candidate].map(({ slots }) => slots.map(({ slot }) => slot).join(' '));
    if (names[0] !== names[1]) return { failures: [`it draws the slots ${names[1]} instead of ${names[0]}`], distance: 0 };
    const failures = [];
    let distance = 0;
    const offsets = [0, 0];
    for (const [i, expected] of reference.slots.entries()) {
        const found = candidate.slots[i];
        const fail = (problem) => failures.push(`slot ${expected.slot} ${problem}`);
        if (!Number.isSafeInteger(expected.page) || expected.page < 0 || expected.page !== found.page) {
            fail(`has atlas page ${found.page} instead of ${expected.page}`);
        }
        if (expected.blend !== found.blend) fail(`has blend ${found.blend} instead of ${expected.blend}`);
        for (const [key, size] of [['color', 4], ['dark', 3]]) {
            const [a, b] = [expected[key], found[key]];
            if (key === 'dark' && a === null && b === null) continue;
            if (![a, b].every((color) => color?.length === size && color.every(Number.isFinite))
                || !a.every((value, c) => Math.abs(value - b[c]) <= LIMIT.color)) {
                fail(`has ${key} ${b} instead of ${a}`);
            }
        }
        const [a, b] = [reference, candidate].map(({ points, slots }, side) => {
            const start = offsets[side];
            offsets[side] += slots[i].vertices * 4;
            return points.subarray(start, offsets[side]);
        });
        if (!validSlot(expected, a) || !validSlot(found, b)) {
            fail('has invalid geometry');
            continue;
        }
        const tolerance = LIMIT.area * Math.max(expected.area, 1);
        if (Math.abs(found.area - expected.area) > tolerance) {
            fail(`has an area of ${found.area} instead of ${expected.area}`);
        }
        const sameCounts = found.vertices === expected.vertices && found.indices === expected.indices;
        const clipped = expected.clipped === true;
        if (!sameCounts && !clipped) {
            fail('has different vertex or index counts');
            continue;
        }
        let [far, farUv] = [Infinity, Infinity];
        if (expected.region === true && !clipped) {
            const region = compareRegion(a, b, expected.triangles, found.triangles);
            if (!region) {
                fail('does not form a region from two triangles sharing a diagonal');
                continue;
            }
            [far, farUv] = region;
        } else if (sameCounts) {
            if (sameTriangles(expected.triangles, found.triangles)) {
                // At equal barycentric coordinates the error cannot exceed the largest corner error.
                [far, farUv] = distanceInOrder(a, b);
            } else if (!clipped) {
                fail('draws different triangles or draws them in a different order');
                continue;
            }
            if (clipped && far > LIMIT.position) {
                // After clipping the same triangles may use different vertex numbers.
                [far, farUv] = trianglesInOrder(a, b, expected.triangles, found.triangles);
            }
        }
        if (clipped && far > LIMIT.position) {
            const result = compareClipped(a, b, expected.triangles, found.triangles);
            if (!(result.missed <= tolerance)) fail(`has a clipped coverage error of ${result.missed}`);
            far = result.distance;
            farUv = result.uv;
        }
        if (!(far <= LIMIT.position)) fail(`has vertices that are ${far.toFixed(3)} away`);
        if (!(farUv <= LIMIT.uv)) fail(`has texture coordinates that are ${farUv.toFixed(5)} away`);
        distance = Math.max(distance, far);
    }
    if (offsets[0] !== reference.points.length || offsets[1] !== candidate.points.length) {
        failures.push('point count does not match the slots');
    }
    return { failures, distance };
}

function validSlot({ vertices, indices, triangles, area }, points) {
    return Number.isSafeInteger(vertices) && vertices >= 0 && points.length === 4 * vertices
        && Number.isSafeInteger(indices) && indices >= 0 && indices % 3 === 0
        && Number.isFinite(area) && area >= 0 && points.every(Number.isFinite)
        && Array.isArray(triangles) && triangles.length === indices
        && triangles.every((i) => Number.isSafeInteger(i) && i >= 0 && i < vertices);
}

/** Keep the draw order of overlapping triangles, allowing each to start at any of its corners. */
function sameTriangles(a, b) {
    for (let i = 0; i < a.length; i += 3) {
        const x = b[i];
        const y = b[i + 1];
        const z = b[i + 2];
        if (a[i] === x && a[i + 1] === y && a[i + 2] === z) continue;
        if (a[i] === y && a[i + 1] === z && a[i + 2] === x) continue;
        if (a[i] === z && a[i + 1] === x && a[i + 2] === y) continue;
        return false;
    }
    return true;
}

/** The largest differences between positions and between texture coordinates. */
function distanceInOrder(a, b) {
    const distance = [0, 0];
    for (let i = 0; i < a.length; i++) {
        const kind = i % 4 < 2 ? 0 : 1;
        distance[kind] = Math.max(distance[kind], Math.abs(a[i] - b[i]));
    }
    return distance;
}

/** A cyclic correspondence of three or four corners, keeping each UV with its position. */
function distanceWithRotation(a, b, left, right) {
    let best = Infinity;
    let result;
    for (let offset = 0; offset < left.length; offset++) {
        const distance = [0, 0];
        for (const [i, index] of left.entries()) {
            const other = right[(i + offset) % right.length];
            for (let k = 0; k < 4; k++) {
                const kind = k < 2 ? 0 : 1;
                distance[kind] = Math.max(distance[kind], Math.abs(a[4 * index + k] - b[4 * other + k]));
            }
        }
        const score = Math.max(distance[0] / LIMIT.position, distance[1] / LIMIT.uv);
        if (score < best) {
            best = score;
            result = distance;
        }
    }
    return result;
}

function trianglesInOrder(a, b, left, right) {
    const distance = [0, 0];
    for (let i = 0; i < left.length; i += 3) {
        const pair = distanceWithRotation(a, b, left.slice(i, i + 3), right.slice(i, i + 3));
        distance[0] = Math.max(distance[0], pair[0]);
        distance[1] = Math.max(distance[1], pair[1]);
    }
    return distance;
}

/** In a region the four vertices run around the perimeter. The triangles must share two opposite corners. */
function diagonal(triangles) {
    const first = new Set(triangles.slice(0, 3));
    const second = new Set(triangles.slice(3));
    const common = [...first].filter((i) => second.has(i));
    if (first.size !== 3 || second.size !== 3 || common.length !== 2 || Math.abs(common[0] - common[1]) !== 2) {
        return undefined;
    }
    return common;
}

function compareRegion(a, b, left, right) {
    if (a.length !== 16 || left.length !== 6) return undefined;
    const x = diagonal(left);
    const y = diagonal(right);
    if (!x || !y) return undefined;
    const corners = [0, 1, 2, 3];
    const distance = distanceWithRotation(a, b, corners, corners);
    // Both diagonals split the local unit square into four triangles. The two interpolants are affine on each.
    // Their largest difference is at a corner or at the center, even when a bone squashes a region flat.
    for (let i = 0; i < 4; i++) {
        const first = (a[4 * x[0] + i] + a[4 * x[1] + i]) / 2;
        const second = (b[4 * y[0] + i] + b[4 * y[1] + i]) / 2;
        const kind = i < 2 ? 0 : 1;
        distance[kind] = Math.max(distance[kind], Math.abs(first - second));
    }
    return distance;
}
