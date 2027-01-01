// Both sides have to draw the same before anything is measured.

/** The strict limits of section 4 in PLAN.md. */
export const TOLERANCE = 4;
export const MAX_SHARE = 0.006;
/** How much the sizes of texts may differ, because browsers draw letters in their own way. */
const TEXT_TOLERANCE = 0.05;
/** So their pictures are compared as means of squares with this side. */
const SQUARE = 16;
/** With many texts on top of each other, Chrome and rpixi differ by 40. If one is missing, they differ by 80. */
const SQUARE_TOLERANCE = 60;

/**
 * Compares two pictures as RGBA.
 *
 * @param maxShare - 0 for scenes that show with a few pixels what has happened
 * @returns `share` of the pixels that differ, `worst` difference of a channel, and `problem` if they are refused
 */
export function comparePictures(left, right, maxShare = MAX_SHARE) {
    if (left.length !== right.length || left.length === 0) {
        return { share: 1, worst: 255, problem: 'the pictures have different sizes' };
    }
    let [different, worst] = [0, 0];
    for (let i = 0; i < left.length; i += 4) {
        let most = 0;
        for (let channel = i; channel < i + 4; channel++) {
            most = Math.max(most, Math.abs(left[channel] - right[channel]));
        }
        worst = Math.max(worst, most);
        if (most > TOLERANCE) different++;
    }
    const share = different / (left.length / 4);
    const result = { share, worst };
    if (isPlain(left) || isPlain(right)) result.problem = 'nothing is drawn';
    else if (share > maxShare) result.problem = `${(share * 100).toFixed(2)} % of the pixels differ`;
    return result;
}

/** Whether all pixels have the same color. Two sides that fail in the same way would look alike. */
function isPlain(picture) {
    const words = new Uint32Array(picture.buffer, picture.byteOffset, picture.length / 4);
    return words.every((word) => word === words[0]);
}

/** The largest difference between the means of any channel in a square of both pictures. */
function worstSquare(left, right, width) {
    const columns = Math.ceil(width / SQUARE);
    const rows = Math.ceil(left.length / 4 / width / SQUARE);
    const sums = new Float64Array(columns * rows * 4);
    for (let i = 0; i < left.length; i++) {
        const pixel = i >> 2;
        const column = Math.floor((pixel % width) / SQUARE);
        const row = Math.floor(pixel / width / SQUARE);
        sums[(row * columns + column) * 4 + (i % 4)] += left[i] - right[i];
    }
    return sums.reduce((most, sum) => Math.max(most, Math.abs(sum)), 0) / SQUARE ** 2;
}

/**
 * Compares what two sides say about their texts, like `comparePictures`. Each side is the result of the metric
 * `picture`, with `blocks`: a list of `{ text, size, lines, width, height }`. They only say how it was laid out, so the
 * pictures still have to show about the same.
 */
export function compareTexts({ blocks: left, pixels, width: columns }, { blocks: right, pixels: others }) {
    if (pixels.length !== others.length) return { problem: 'the pictures have different sizes' };
    if (isPlain(pixels) || isPlain(others)) return { problem: 'nothing is drawn' };
    if (left.length !== right.length || left.length === 0) return { problem: 'there are not as many texts' };
    let worst = 0;
    for (const [i, one] of left.entries()) {
        const other = right[i];
        const different = ['text', 'size', 'lines'].find((key) => one[key] !== other[key]);
        if (different) return { problem: `the ${different} of text ${i} differs` };
        for (const key of ['width', 'height']) {
            if (!(one[key] > 0 && other[key] > 0)) return { problem: `the ${key} of text ${i} is missing` };
            worst = Math.max(worst, Math.abs(one[key] / other[key] - 1));
        }
    }
    const square = worstSquare(pixels, others, columns);
    let problem;
    if (worst > TEXT_TOLERANCE) problem = `sizes differ by ${(worst * 100).toFixed(1)} %`;
    else if (square > SQUARE_TOLERANCE) problem = `a square of ${SQUARE} pixels differs by ${square.toFixed(0)}`;
    return { worst, square, problem };
}
