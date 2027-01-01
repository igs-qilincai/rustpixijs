// Decides whether rpixi-spine has computed the same slots as the official runtime.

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
    let first = 0;
    for (const [i, expected] of reference.slots.entries()) {
        const found = candidate.slots[i];
        const fail = (problem) => failures.push(`slot ${expected.slot} ${problem}`);
        for (const key of ['blend', 'vertices', 'indices']) {
            if (found[key] !== expected[key]) fail(`has ${key} ${found[key]} instead of ${expected[key]}`);
        }
        for (const key of ['color', 'dark']) {
            const [a, b] = [expected[key], found[key]];
            const isSame = a && b ? a.every((value, c) => Math.abs(value - b[c]) <= LIMIT.color) : a === b;
            if (!isSame) fail(`has ${key} ${b} instead of ${a}`);
        }
        if (found.vertices !== expected.vertices) break;
        const [a, b] = [reference, candidate].map(({ points }) => {
            return points.subarray(first * 4, (first + expected.vertices) * 4);
        });
        let [far, farUv] = distanceInOrder(a, b);
        // Rectangles start at another corner. So they are divided along the other diagonal, and clipping leaves other
        // vertices within the same outline.
        if (far > LIMIT.position || farUv > LIMIT.uv) [far, farUv] = distanceOfSets(a, b);
        if (far > LIMIT.position || farUv > LIMIT.uv) [far, farUv] = distanceInOrder(boxOf(a), boxOf(b));
        if (!(Math.abs(found.area - expected.area) <= LIMIT.area * Math.max(expected.area, 1))) {
            fail(`has an area of ${found.area} instead of ${expected.area}`);
        }
        if (!(far <= LIMIT.position)) fail(`has vertices that are ${far.toFixed(3)} away`);
        if (!(farUv <= LIMIT.uv)) fail(`has texture coordinates that are ${farUv.toFixed(5)} away`);
        distance = Math.max(distance, far);
        first += expected.vertices;
    }
    return { failures, distance };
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

/** The smallest and largest of each of the four numbers. */
function boxOf(points) {
    const box = [Infinity, Infinity, Infinity, Infinity, -Infinity, -Infinity, -Infinity, -Infinity];
    for (const [i, value] of points.entries()) {
        box[i % 4] = Math.min(box[i % 4], value);
        box[(i % 4) + 4] = Math.max(box[(i % 4) + 4], value);
    }
    return box;
}
