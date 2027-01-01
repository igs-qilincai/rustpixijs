// The rules of section 8 in PLAN.md for turning times into results.

/** Results that are closer than this are not told apart. */
export const SAME = 0.05;
/** Two steps up and two down of the clock that browsers have. Differences up to this are not told apart either. */
const CLOCK_MS = 0.02;
/** Times below this are only a few steps of the clock, so their ratio says nothing. */
const SHORT_MS = 0.05;
export const FRAME_60_FPS_MS = 1000 / 60;

export function quantile(values, share) {
    if (values.length === 0) return undefined;
    const sorted = values.toSorted((a, b) => a - b);
    const at = (sorted.length - 1) * share;
    const [low, high] = [sorted[Math.floor(at)], sorted[Math.ceil(at)]];
    return low + (high - low) * (at % 1);
}

export const median = (values) => quantile(values, 0.5);

/** The repetitions are the samples, and not the frames. */
export function summarize(values) {
    return { median: median(values), min: Math.min(...values), max: Math.max(...values), count: values.length };
}

/**
 * Compares two results of `summarize`, where less is better.
 *
 * @returns `ratio`: how many times as long theirs takes, or `undefined` if one of them is too short to tell.
 *     `difference` in milliseconds. `verdict`: `faster`, `slower` or `same`, for ours
 */
export function compare(ours, theirs) {
    const ratio = theirs.median / ours.median;
    const overlaps = ours.min <= theirs.max && theirs.min <= ours.max;
    const difference = Math.abs(theirs.median - ours.median);
    const isClose = Math.max(ratio, 1 / ratio) - 1 < SAME || difference <= CLOCK_MS;
    const verdict = overlaps || isClose ? 'same' : ratio > 1 ? 'faster' : 'slower';
    const isShort = Math.min(theirs.median, ours.median) < SHORT_MS;
    return { ratio: isShort ? undefined : ratio, difference, overlaps, verdict };
}

/**
 * How many objects can be drawn in `limit` milliseconds, between the two measured numbers around it.
 *
 * @param points - pairs of a number of objects and its time
 * @returns `count`, or `above` or `below` if the limit is outside of what was measured
 */
export function objectsWithin(points, limit = FRAME_60_FPS_MS) {
    const sorted = points.toSorted(([a], [b]) => a - b);
    if (sorted.length === 0) return undefined;
    if (sorted[0][1] > limit) return { below: sorted[0][0] };
    const next = sorted.findIndex(([, time]) => time > limit);
    if (next < 0) return { above: sorted.at(-1)[0] };
    const [[fromCount, fromTime], [toCount, toTime]] = [sorted[next - 1], sorted[next]];
    return { count: Math.round(fromCount + ((toCount - fromCount) * (limit - fromTime)) / (toTime - fromTime)) };
}

export function geometricMean(ratios) {
    return Math.exp(ratios.reduce((sum, ratio) => sum + Math.log(ratio), 0) / ratios.length);
}
