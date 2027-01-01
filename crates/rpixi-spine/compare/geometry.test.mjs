import assert from 'node:assert/strict';
import test from 'node:test';

import { compareGeometry, comparePose } from './geometry.mjs';
import { areaOf } from './shots.mjs';

const square = [[0, 0, 0, 0], [10, 0, 1, 0], [10, 10, 1, 1], [0, 10, 0, 1]];
const fan = [0, 1, 4, 1, 2, 4, 2, 3, 4, 3, 0, 4];

function shot(corners = square, triangles = [0, 1, 2, 2, 3, 0], clipped = false) {
    const points = Float32Array.from(corners.flat());
    const slot = {
        slot: 7, page: 0, blend: 'normal', color: [1, 1, 1, 1], dark: null,
        vertices: corners.length, indices: triangles.length, area: areaOf(points, triangles), triangles, clipped,
    };
    return { points, slots: [slot] };
}

function matches(a, b) {
    assert.deepEqual(compareGeometry(a, b).failures, []);
}

function differs(a, b) {
    assert.ok(compareGeometry(a, b).failures.length > 0);
}

test('a pose includes inactive bones, both axes, translations and slots without images', () => {
    const m = [1, 0, 0, 1, 10, 5];
    const pose = { bones: [m, null], order: [0, 1], attachments: [null, 'clip'] };
    assert.deepEqual(comparePose(pose, structuredClone(pose)), { failures: [], distance: 0 });
    for (const variant of [
        { bones: [m, m] }, { bones: [m] }, { bones: undefined }, { attachments: [null, null] }, { order: [1, 0] },
        ...m.map((_, i) => ({ bones: [m.with(i, m[i] + 0.1), null] })),
        ...[Infinity, NaN, null].map((bad) => ({ bones: [m.with(1, bad), null] })),
    ]) {
        assert.ok(comparePose(pose, { ...pose, ...variant }).failures.length > 0);
    }
});

test('an identical mesh on another page is a different image', () => {
    const other = shot();
    other.slots[0].page = 1;
    differs(shot(), other);
    other.slots[0].page = -1;
    differs(other, other);
});

function region(corners = square) {
    const reference = shot(corners);
    reference.slots[0].region = true;
    return reference;
}

test('a rectangle can start at another corner, with each UV still at its own position', () => {
    matches(region(), shot([square[3], ...square.slice(0, 3)]));
    matches(region(), shot(square, [0, 1, 3, 1, 2, 3]));
    const flat = square.map(([x, , u, v]) => [x, 0, u, v]);
    matches(region(flat), shot([flat[3], ...flat.slice(0, 3)]));
    const mirror = square.map(([x, y, u, v]) => [x, y, 1 - u, v]);
    differs(region(), shot(mirror));
    differs(shot(), shot(mirror));
    differs(shot(square, undefined, true), shot(mirror));
});

test('unclipped meshes must retain the triangles of the original attachment', () => {
    differs(shot(), shot(square, [0, 1, 2, 1, 2, 3]));
    const missing = shot();
    delete missing.slots[0].triangles;
    differs(missing, shot());
    differs(shot(), missing);
});

test('an unclipped region cannot contain overlapping triangles instead of a diagonal', () => {
    differs(region(), shot(square, [0, 1, 2, 1, 2, 3]));
});

test('changing the diagonal must preserve the UV at the crossing even without clipping', () => {
    const warped = square.map((corner) => [...corner]);
    warped[2][2] = 0.75;
    const alternate = shot(warped, [0, 1, 3, 1, 2, 3]);
    differs(shot(warped), alternate);
    differs(region(warped), alternate);
});

test('a corner rotation on a folded mesh keeps its two UV layers distinct', () => {
    const layer = square.slice(0, 3);
    const folded = [...layer, ...layer.map(([x, y, u, v]) => [x, y, u + 0.25, v])];
    for (const clipped of [true, false]) {
        const reference = shot(folded, [0, 1, 2, 3, 4, 5], clipped);
        matches(reference, shot(folded, [1, 2, 0, 3, 4, 5]));
        differs(reference, shot(folded, [3, 4, 5, 1, 2, 0]));
    }
    const reordered = [...folded.slice(3), ...folded.slice(0, 3)];
    matches(shot(folded, [0, 1, 2, 3, 4, 5], true), shot(reordered, [3, 4, 5, 0, 1, 2]));
});

test('a large mesh is checked through the final triangle, including its draw order', () => {
    const corners = [];
    const triangles = [];
    const rotated = [];
    for (let i = 0; i < 4096; i++) {
        const n = corners.length;
        corners.push([i, 0, 0, 0], [i + 1, 0, 1, 0], [i, 1, 0, 1]);
        triangles.push(n, n + 1, n + 2);
        rotated.push(n + 1, n + 2, n);
    }
    const reference = shot(corners, triangles);
    matches(reference, shot(corners, rotated));
    rotated.splice(-3, 3, 0, 1, 2);
    differs(reference, shot(corners, rotated));
});

test('non-finite geometry fails on either side, even after JSON turns NaN into null', () => {
    for (const bad of [NaN, Infinity, -Infinity]) {
        for (const i of [0, 2]) {
            const invalid = shot();
            invalid.points[i] = bad;
            differs(shot(), invalid);
            differs(invalid, shot());
        }
        for (const value of [bad, null]) {
            const invalid = shot();
            invalid.slots[0].area = value;
            differs(invalid, shot());
            invalid.slots[0].area = 100;
            invalid.slots[0].color[1] = value;
            differs(shot(), invalid);
        }
    }
});

test('only clipping in the reference permits a new triangulation with interpolated UVs', () => {
    const split = shot([...square, [5, 5, 0.5, 0.5]], fan);
    const clipped = shot(square, undefined, true);
    differs(shot(), split);
    matches(clipped, split);
    split.points[18] -= 0.01;
    differs(clipped, split);
});

test('changing the diagonal of a clipped quad can change the UV at the crossing', () => {
    const warped = square.map((corner) => [...corner]);
    warped[2][2] = 0.75;
    differs(shot(warped, undefined, true), shot(warped, [0, 1, 3, 1, 2, 3]));
});

test('equal area and matching corners do not allow a hole and an overlap', () => {
    differs(shot(square, undefined, true), shot(square, [0, 1, 2, 1, 2, 3]));
    const triangle = [square[0], square[1], square[3]];
    const midpoints = [[5, 0, 0.5, 0], [0, 5, 0, 0.5], [5, 5, 0.5, 0.5]];
    const corners = [0, 3, 4, 1, 5, 3, 2, 4, 5];
    const reference = shot(triangle, [0, 1, 2], true);
    matches(reference, shot([...triangle, ...midpoints], [...corners, 3, 5, 4]));
    // Draw the first corner twice and omit the center. Both changes are inside the same reference triangle.
    differs(reference, shot([...triangle, ...midpoints], [...corners, 0, 3, 4]));
});

test('missing or out-of-range indices cannot prove a clipped subdivision', () => {
    const clipped = shot(square, undefined, true);
    const split = shot([...square, [5, 5, 0.5, 0.5]], fan);
    for (const indices of [undefined, null, [], [5, ...fan.slice(1)], [NaN, ...fan.slice(1)]]) {
        split.slots[0].triangles = indices;
        differs(clipped, split);
    }
});

test('a subdivision changes the offset of all later slots on just one side', () => {
    const following = shot();
    following.slots[0].slot = 8;
    const pair = ({ slots, points }) => ({
        slots: [...slots, ...following.slots],
        points: Float32Array.from([...points, ...following.points]),
    });
    const reference = pair(shot(square, undefined, true));
    const candidate = pair(shot([...square, [5, 5, 0.5, 0.5]], fan));
    matches(reference, candidate);
    candidate.points[22] = 0.1;
    differs(reference, candidate);
});
