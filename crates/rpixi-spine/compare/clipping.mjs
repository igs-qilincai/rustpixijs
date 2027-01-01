// The two runtimes can split a rectangle on different diagonals before clipping it. Compare their triangles in
// skeleton space. On each intersection polygon both UV maps are affine, so the largest error is at a corner.

function cross(a, b, p) {
    return (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
}

function mix(a, b, t) {
    return a.map((x, i) => x + (b[i] - x) * t);
}

function trianglesOf(points, indices) {
    const triangles = [];
    for (let i = 0; i < indices.length; i += 3) {
        const [a, b, c] = indices.slice(i, i + 3).map((index) => points[index]);
        const area = cross(a, b, c) / 2;
        if (area === 0) continue;
        triangles.push({ corners: area > 0 ? [a, b, c] : [a, c, b], area: Math.abs(area) });
    }
    return triangles;
}

/** Clip a polygon to the left of an edge. Keep its UVs at new intersections. */
function clip(polygon, a, b) {
    const result = [];
    let previous = polygon.at(-1);
    let from = cross(a, b, previous);
    for (const point of polygon) {
        const to = cross(a, b, point);
        if ((from < 0) !== (to < 0)) result.push(mix(previous, point, from / (from - to)));
        if (to >= 0) result.push(point);
        previous = point;
        from = to;
    }
    return result;
}

function uvError(point, { corners: [a, b, c], area }) {
    const s = cross(c, a, point) / (2 * area);
    const t = cross(a, b, point) / (2 * area);
    const error = (i) => Math.abs(point[i] - (a[i] + (b[i] - a[i]) * s + (c[i] - a[i]) * t));
    return Math.max(error(2), error(3));
}

function overlap(first, second, checkUv) {
    let polygon = first.corners;
    for (let i = 0; i < 3; i++) {
        polygon = clip(polygon, second.corners[i], second.corners[(i + 1) % 3]);
        if (polygon.length < 3) return 0;
    }
    let area = 0;
    for (let i = 2; i < polygon.length; i++) area += Math.abs(cross(polygon[0], polygon[i - 1], polygon[i])) / 2;
    if (checkUv && area > 0) {
        for (const point of polygon) checkUv(uvError(point, second));
    }
    return area;
}

/** Integral of the squared number of triangles at each position. Each overlapping pair counts twice. */
function squaredCoverage(triangles) {
    let sum = 0;
    for (const [i, triangle] of triangles.entries()) {
        sum += triangle.area;
        for (let j = 0; j < i; j++) sum += 2 * overlap(triangle, triangles[j]);
    }
    return sum;
}

/** A vertex can lie just outside the other mesh due to rounding. Compare it to the nearest point on a triangle. */
function nearest(point, triangle) {
    const { corners } = triangle;
    const inside = corners.every((a, i) => cross(a, corners[(i + 1) % 3], point) >= 0);
    if (inside) return [0, uvError(point, triangle)];
    let best = [Infinity, Infinity];
    for (const [i, a] of corners.entries()) {
        const b = corners[(i + 1) % 3];
        const dx = b[0] - a[0];
        const dy = b[1] - a[1];
        const t = ((point[0] - a[0]) * dx + (point[1] - a[1]) * dy) / (dx * dx + dy * dy);
        const [x, y, u, v] = mix(a, b, Math.max(0, Math.min(1, t)));
        const distance = Math.max(Math.abs(x - point[0]), Math.abs(y - point[1]));
        if (distance < best[0]) best = [distance, Math.max(Math.abs(u - point[2]), Math.abs(v - point[3]))];
    }
    return best;
}

export function compareClipped(a, b, left, right) {
    const unpack = (points) => Array.from({ length: points.length / 4 }, (_, i) => {
        return Array.from(points.subarray(4 * i, 4 * i + 4));
    });
    const [p, q] = [unpack(a), unpack(b)];
    const first = trianglesOf(p, left);
    const second = trianglesOf(q, right);
    let distance = 0;
    let uv = 0;
    for (const [points, triangles] of [[p, second], [q, first]]) {
        for (const point of points) {
            let best = [Infinity, Infinity];
            for (const triangle of triangles) {
                const pair = nearest(point, triangle);
                if (pair[0] < best[0] || (pair[0] === best[0] && pair[1] < best[1])) best = pair;
            }
            distance = Math.max(distance, best[0]);
            uv = Math.max(uv, best[1]);
        }
    }
    // Integrate (first coverage - second coverage)². Even within one triangle an overlap cannot cancel a hole.
    let missed = squaredCoverage(first) + squaredCoverage(second);
    const checkUv = (error) => { uv = Math.max(uv, error); };
    for (const x of first) {
        for (const y of second) missed -= 2 * overlap(x, y, checkUv);
    }
    return { distance, uv, missed };
}
