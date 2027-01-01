// How many copies of a demo the performance measurement uses. Section 8 of PLAN.md starts with the number at which
// PixiJS needs 4 ms per frame on WebGL, and goes down until PixiJS can run it on both backends.

import { LAST_STEP, capture } from './capture.mjs';
import { COPIES, pixiJobs } from './inventory.mjs';

/**
 * Goes down from `start` until every backend of PixiJS finishes a whole measurement. Each attempt has a Chrome of its
 * own, because one that ran out of memory spoils the next.
 *
 * @param start - the number of copies to begin with
 * @returns `copies`, or null when not even one works, and `failed` for `copies_failed` in demos.toml
 */
export async function findCopies(manifest, demo, start) {
    const until = demo.measure?.[1] ?? LAST_STEP;
    const failed = [];
    for (const copies of COPIES.filter((level) => level <= start).reverse()) {
        const failure = await tryCopies(manifest, demo, { copies, until });
        if (!failure) return { copies, failed };
        failed.unshift({ copies, ...failure });
    }
    return { copies: null, failed };
}

async function tryCopies(manifest, demo, options) {
    for (const job of pixiJobs(manifest, { demos: [demo.id] })) {
        let errors;
        const onResult = (_, result) => ({ errors } = result);
        await capture(manifest, [{ ...job, measure: true }], { ...options, onResult });
        if (errors.length > 0) return { cell: job.cell, reason: errors[0].split('\n')[0].replace(/^Error: /, '') };
    }
}

/**
 * Sets `copies`, `light` and `copies_failed` of one demo, and leaves the rest of the text of demos.toml as it is.
 *
 * @param fields.copies - undefined leaves it out
 * @param fields.light - undefined leaves it as it is, or out if there are other copies than before. The list is not valid
 *     then, so nobody can overlook it
 */
export function recordCopies(text, id, { copies, light, failed }) {
    const start = text.indexOf(`\n[[demo]]\nid = ${JSON.stringify(id)}\n`);
    if (start < 0) throw new Error(`there is no demo ${id}`);
    const next = text.indexOf('\n[[demo]]\n', start + 1);
    const end = next < 0 ? text.length : next;
    const old = text.slice(start, end);
    if (old.includes(`\ncopies = ${copies}\n`)) light ??= /^light = (.*)$/m.exec(old)?.[1];
    const lines = failed.map(
        (entry) => `    { copies = ${entry.copies}, cell = "${entry.cell}", reason = ${JSON.stringify(entry.reason)} },\n`,
    );
    const added =
        (copies === undefined ? '' : `copies = ${copies}\n`) +
        (light === undefined ? '' : `light = ${light}\n`) +
        (lines.length === 0 ? '' : `copies_failed = [\n${lines.join('')}]\n`);
    const entry = old
        .replace(/^copies = \d+\n/m, '')
        .replace(/^light = .*\n/m, '')
        .replace(/^copies_failed = \[\n(?: .*\n)*\]\n/m, '')
        .replace(/^enlarge = .*\n(?:enlarge_reason = .*\n)?/m, (found) => found + added);
    return text.slice(0, start) + entry + text.slice(end);
}
