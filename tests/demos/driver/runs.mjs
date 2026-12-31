// Sets of pixels, as lists of `start, length, start, length ...`. The pages use this file as well.

/** The pixels in which two pictures differ, according to `differs(left, i, right, i)`. */
export function changedRuns(left, right, differs) {
    const [a, b] = [left, right].map(({ buffer, byteOffset, length }) => new Uint32Array(buffer, byteOffset, length / 4));
    const runs = [];
    let isInside = false;
    for (let i = 0; i < a.length; i++) {
        const isChanged = a[i] !== b[i] && differs(left, i, right, i);
        if (isChanged && isInside) runs[runs.length - 1]++;
        else if (isChanged) runs.push(i, 1);
        isInside = isChanged;
    }
    return runs;
}

export function* pixelsOfRuns(runs) {
    for (let i = 0; i < runs.length; i += 2) for (let j = 0; j < runs[i + 1]; j++) yield runs[i] + j;
}

/** Joins lists, each after its length. */
export function packRuns(lists) {
    return Uint32Array.from(lists.flatMap((runs) => [runs.length, ...runs]));
}

export function unpackRuns(packed) {
    const lists = [];
    for (let at = 0; at < packed.length; at += packed[at] + 1) lists.push(packed.subarray(at + 1, at + 1 + packed[at]));
    return lists;
}
