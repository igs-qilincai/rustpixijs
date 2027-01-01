// The rules of section 8 in PLAN.md for turning times into results.

/** Results that are closer than this are not told apart. */
export const SAME = 0.05;
/** Upper end of the range where enlarged demos need more repetitions. */
const CLOSE = 0.15;
/**
 * Two steps up and two down of the clock that browsers have. Medians of single frames that differ by up to this are not
 * told apart either.
 */
export const CLOCK_MS = 0.02;
/** Times below this are only a few steps of the clock, so their ratio says nothing. */
const SHORT_MS = 0.05;
/** Smaller shares of waiting could be chance. */
const WAITING = 0.2;
export const FRAME_60_FPS_MS = 1000 / 60;

export function quantile(values, share) {
    if (values.length === 0) return undefined;
    const sorted = values.toSorted((a, b) => a - b);
    const at = (sorted.length - 1) * share;
    const [low, high] = [sorted[Math.floor(at)], sorted[Math.ceil(at)]];
    return low + (high - low) * (at % 1);
}

export const median = (values) => quantile(values, 0.5);

/**
 * The quantile of the times of single frames, which the page and the desktop count by microseconds.
 *
 * @param counted - pairs of a time and how often it was measured, from the shortest time to the longest
 */
export function quantileOf(counted, share) {
    const total = counted.reduce((sum, [, count]) => sum + count, 0);
    if (total === 0) return undefined;
    const valueAt = (index) => counted.find(([, count]) => (index -= count) < 0)[0];
    const at = (total - 1) * share;
    const [low, high] = [valueAt(Math.floor(at)), valueAt(Math.ceil(at))];
    return low + (high - low) * (at % 1);
}

export const medianOf = (counted) => quantileOf(counted, 0.5);

/** Also with the few frames that take much longer, like a time that is divided by the number of frames. */
export function meanOf(counted) {
    const sum = (valueOf) => counted.reduce((total, pair) => total + valueOf(pair), 0);
    return sum(([time, count]) => time * count) / sum(([, count]) => count);
}

/**
 * How much of its time the main thread only waits at least. A thread that works uses as much of the processor as its time,
 * and its process cannot use less than that.
 *
 * @param threadMs - the mean time of the main thread for a frame
 * @param processMs - what the process of the page used of the processor for a frame. Other threads, which collect garbage
 *     for example, and a processor that is slower can hide that the thread waits
 * @returns a share, or `undefined` if it is too small to tell
 */
export function waitingShare(threadMs, processMs) {
    // Allow for rounding at exactly 20 %. For example, 0.35 * 0.8 is slightly below 0.28.
    const limit = (1 - WAITING) * threadMs;
    if (threadMs >= SHORT_MS && processMs <= limit + Number.EPSILON * threadMs) {
        return Math.max(WAITING, (threadMs - processMs) / threadMs);
    }
    return undefined;
}

/** The frames of several runs together. */
export const merge = (lists) => lists.flat().sort(([a], [b]) => a - b);

/** The repetitions are the samples, and not the frames. */
export function summarize(values) {
    return { median: median(values), min: Math.min(...values), max: Math.max(...values), count: values.length };
}

/** The same boundaries decide both the verdict and whether to measure a demo again. */
export function timeGap(ours, theirs, clockMs = 0) {
    const difference = Math.abs(theirs.median - ours.median);
    const shorter = Math.min(ours.median, theirs.median);
    // Subtraction can make the gap between 350 and 370 µs look larger than 0.02 ms.
    // Allow for rounding of the two medians and the percentage of the shorter time.
    const rounding = 2 * Number.EPSILON * Math.max(ours.median, theirs.median);
    return {
        difference,
        overlaps: ours.min <= theirs.max && theirs.min <= ours.max,
        withinClock: clockMs > 0 && difference <= clockMs + rounding,
        atLeastFivePercent: difference >= shorter * SAME - rounding,
        atMostFifteenPercent: difference <= shorter * CLOSE + rounding,
    };
}

/**
 * Compares two results of `summarize`, where less is better.
 *
 * @param options.clockMs - `CLOCK_MS` if every sample is the time of one frame, which the clock of the browser has rounded.
 *     The mean of many frames and the times of the GPU are more precise
 * @returns `ratio`: how many times as long theirs takes, or `undefined` if one of them is too short to tell.
 *     `difference` in milliseconds. `verdict`: `faster`, `slower` or `same`, for ours
 */
export function compare(ours, theirs, { clockMs = 0 } = {}) {
    const ratio = theirs.median / ours.median;
    const { difference, overlaps, withinClock, atLeastFivePercent } = timeGap(ours, theirs, clockMs);
    const verdict = overlaps || withinClock || !atLeastFivePercent ? 'same' : ratio > 1 ? 'faster' : 'slower';
    const isShort = clockMs > 0 && Math.min(theirs.median, ours.median) < SHORT_MS;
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

/** What the value of a check of the calibration has to be. */
export const expectedOf = ({ expected, most }) => (most === undefined ? `${expected}` : `at most ${most}`);

export function geometricMean(ratios) {
    return Math.exp(ratios.reduce((sum, ratio) => sum + Math.log(ratio), 0) / ratios.length);
}
