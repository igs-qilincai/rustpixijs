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
        let [far, farUv] = sameCounts ? distanceInOrder(a, b) : [Infinity, Infinity];
        const changed = far > LIMIT.position || farUv > LIMIT.uv;
        if (expected.clipped === true && (changed || !sameTriangles(expected, found))) {
            if (!expected.triangles || !found.triangles) {
                fail('has no triangles to verify the clipping');
                continue;
            }
            const result = compareClipped(a, b, expected.triangles, found.triangles);
            if (!(result.missed <= tolerance)) fail(`has a clipped coverage error of ${result.missed}`);
            far = result.distance;
            farUv = result.uv;
        } else if (!sameCounts) {
            fail('has different vertex or index counts');
            continue;
        } else if (changed) {
            // Unclipped rectangles can start at another corner. Keep each UV with its position.
            [far, farUv] = distanceOfSets(a, b);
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
        && (triangles === undefined || (Array.isArray(triangles) && triangles.length === indices
            && triangles.every((i) => Number.isSafeInteger(i) && i >= 0 && i < vertices)));
}

function sameTriangles(a, b) {
    return a.triangles && b.triangles && a.triangles.every((index, i) => index === b.triangles[i]);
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

/** The same, if every vertex is compared with the closest one of the other side. */
function distanceOfSets(a, b) {
    const distance = [0, 0];
    for (const [from, to] of [[a, b], [b, a]]) {
        for (let i = 0; i < from.length; i += 4) {
            let best = [Infinity, Infinity];
            for (let j = 0; j < to.length; j += 4) {
                const found = distanceInOrder(from.subarray(i, i + 4), to.subarray(j, j + 4));
                if (found[0] + found[1] < best[0] + best[1]) best = found;
            }
            distance[0] = Math.max(distance[0], best[0]);
            distance[1] = Math.max(distance[1], best[1]);
        }
    }
    return distance;
}
