/**
 * What a label shows in a frame. Each one has a number of its own, like the points of players, because Chrome and rpixi
 * remember words: one number for all labels would only be laid out once. It always has five digits, or the side that has
 * drawn more frames would have more letters.
 */
export const numberOf = (step, index, count) => 10_000 + ((step * count + index) % 90_000);

/** The same numbers as src/random.rs: mulberry32. */
export class Random {
    #state;

    constructor(seed) {
        this.#state = seed;
    }

    /** From 0 up to, but without 1. */
    next() {
        this.#state = (this.#state + 0x6d2b79f5) | 0;
        let value = Math.imul(this.#state ^ (this.#state >>> 15), this.#state | 1);
        value ^= value + Math.imul(value ^ (value >>> 7), value | 61);
        return ((value ^ (value >>> 14)) >>> 0) / 4294967296;
    }

    between(low, high) {
        return low + this.next() * (high - low);
    }
}
