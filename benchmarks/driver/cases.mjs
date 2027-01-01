// The scenes and the cases that they consist of.

import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

import { HERE, REFERENCE, ROOT } from './paths.mjs';

const SCENES = join(HERE, 'scenes');
/** The optional Spine scene requires a separate license, build and local reference files. */
export const SPINE_ENABLED = process.env.RPIXI_BENCH_SPINE === '1';

/** What scene.json says about each scene, see the README. */
export function readScenes({ spine = SPINE_ENABLED } = {}) {
    const names = readdirSync(SCENES, { withFileTypes: true }).filter((entry) => entry.isDirectory());
    return names
        .filter(({ name }) => spine || name !== 'spine')
        .map(({ name }) => ({ name, ...JSON.parse(readFileSync(join(SCENES, name, 'scene.json'), 'utf8')) }))
        .sort((a, b) => (a.name < b.name ? -1 : 1));
}

/** The names of those that can be measured, with the one for calibration. */
export const writtenScenes = (scenes) => scenes.filter(({ missing }) => !missing).map(({ name }) => name);

/**
 * Every variant with every number of objects.
 *
 * @param only - beginnings of names, such as `sprites`, `sprites/moving` or `sprites/moving/1000`
 */
export function casesOf(scenes, only = []) {
    const cases = scenes.flatMap(({ name, variants = {}, counts = [], bracket = [], ...scene }) =>
        Object.entries(variants).flatMap(([variant, { params, steps, antialias, ...own }]) => {
            const [regular, more] = [own.counts ?? counts, own.bracket ?? bracket];
            const every = [...regular.map((count) => [count, false]), ...more.map((count) => [count, true])];
            return every.map(([count, isBracket]) => ({
                id: `${name}/${variant}/${count}`,
                scene: name,
                variant,
                count,
                params,
                steps,
                antialias: antialias ?? scene.antialias,
                files: scene.files,
                compares: scene.compares,
                maxShare: scene.maxShare,
                isBracket,
                isCalibration: Boolean(scene.isCalibration),
            }));
        }),
    );
    const isMeant = (id) => only.some((start) => id === start || id.startsWith(`${start}/`));
    const chosen = only.length > 0 ? cases.filter(({ id }) => isMeant(id)) : cases.filter((one) => !one.isCalibration);
    if (chosen.length === 0) throw new Error(`no written scene is called ${only.join(' or ')}`);
    return chosen;
}

/** Where a file is that scene.json names, such as `reference/some/file`. */
export function pathOf(file) {
    const inReference = file.match(/^reference\/(.*)$/)?.[1];
    return inReference ? join(REFERENCE, inReference) : join(ROOT, file);
}
