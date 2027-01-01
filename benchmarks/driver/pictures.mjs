// Both sides have to draw the same before anything is measured.

/** The strict limits of section 4 in PLAN.md. */
export const TOLERANCE = 4;
export const MAX_SHARE = 0.006;

/**
 * Compares two pictures as RGBA.
 *
 * @returns `share` of the pixels that differ, `worst` difference of a channel, and `problem` if they are refused
 */
export function comparePictures(left, right) {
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
    else if (share > MAX_SHARE) result.problem = `${(share * 100).toFixed(2)} % of the pixels differ`;
    return result;
}

/** Whether all pixels have the same color. Two sides that fail in the same way would look alike. */
function isPlain(picture) {
    const words = new Uint32Array(picture.buffer, picture.byteOffset, picture.length / 4);
    return words.every((word) => word === words[0]);
}
