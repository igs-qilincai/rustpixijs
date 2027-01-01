// A slot mask created by the official Spine pipe can miss PixiJS's first transform pass.
// Diagnose that state from PixiJS alone. No rpixi output participates in choosing a reference.

const IDENTITY = [1, 0, 0, 1, 0, 0];
const same = (a, b) => a.length === b.length && a.every((component, i) => component === b[i]);

function matrix({ a, b, c, d, tx, ty }) {
    const values = [a, b, c, d, tx, ty];
    if (!values.every(Number.isFinite)) throw new Error('non-finite reference transform');
    return values;
}

function masksOf(spine, objects) {
    const result = [];
    for (const { slot, size } of objects) {
        const holder = spine.getSlotObject(slot);
        const mask = holder?.mask;
        if (!mask) continue;
        if (mask.parent !== spine || !same(matrix(mask.localTransform), IDENTITY)) {
            throw new Error(`unexpected reference mask parent or local transform in slot ${slot}`);
        }
        result.push({
            slot, size, mask, holder: matrix(holder.groupTransform),
            parent: matrix(spine.groupTransform), transform: matrix(mask.groupTransform),
        });
    }
    return result;
}

/** The only object in a holder is a centered square. A stale mask cannot affect pixels outside its box. */
function boxOf({ holder: [a, b, c, d, tx, ty], size }) {
    const x = (Math.abs(a) + Math.abs(c)) * size / 2;
    const y = (Math.abs(b) + Math.abs(d)) * size / 2;
    return [Math.floor(tx - x), Math.floor(ty - y), Math.ceil(tx + x), Math.ceil(ty + y)];
}

function changedPixels(first, second, boxes) {
    const { width, height, pixels } = first;
    if (second.width !== width || second.height !== height || pixels.length !== width * height * 4
        || second.pixels.length !== pixels.length) throw new Error('incomplete reference picture');
    let count = 0;
    for (let i = 0; i < pixels.length; i += 4) {
        if ([0, 1, 2, 3].every((k) => pixels[i + k] === second.pixels[i + k])) continue;
        const x = i / 4 % width;
        const y = Math.floor(i / 4 / width);
        if (!boxes.some(([l, t, r, b]) => x >= l && x < r && y >= t && y < b)) {
            throw new Error(`reference redraw changed a pixel outside affected slot objects at ${x},${y}`);
        }
        count++;
    }
    return count;
}

/** Draw once unless the first mask has exactly the untouched transform of a newly created Graphics. */
export function referenceShot(spine, objects, number, draw, capture) {
    draw();
    const first = capture();
    const before = masksOf(spine, objects);
    const stale = before.filter(({ parent, transform }) => !same(parent, transform));
    if (!stale.length) return first;
    if (number !== 0 || !stale.every(({ transform }) => same(transform, IDENTITY))) {
        throw new Error(`unexpected reference mask transform at update ${number}`);
    }
    // Neither advance the animation nor update the skeleton again.
    draw();
    const second = capture();
    const after = masksOf(spine, objects);
    if (after.length !== before.length || after.some(({ slot, mask, holder, parent, transform }, i) => {
        const old = before[i];
        return mask !== old.mask || slot !== old.slot || !same(holder, old.holder)
            || !same(parent, old.parent) || !same(transform, parent);
    })) throw new Error('reference slot mask did not acquire its parent transform on the next draw');
    const { pixels: firstPixels, ...pose } = first;
    const { pixels: _, ...next } = second;
    if (JSON.stringify(pose) !== JSON.stringify(next)) throw new Error('reference pose changed between draws');
    const masks = stale.map(({ slot, parent, transform }) => ({ slot, parent, first: transform, redraw: parent }));
    const changed = changedPixels(first, second, stale.map(boxOf));
    return { ...second, firstPixels, maskTrace: { masks, changed } };
}
