// The scenes and the cases that they consist of.

import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';

import { HERE } from './paths.mjs';

const SCENES = join(HERE, 'scenes');

/** What scene.json says about each scene, see the README. */
export function readScenes() {
    const names = readdirSync(SCENES, { withFileTypes: true }).filter((entry) => entry.isDirectory());
    return names
        .map(({ name }) => ({ name, ...JSON.parse(readFileSync(join(SCENES, name, 'scene.json'), 'utf8')) }))
        .sort((a, b) => (a.name < b.name ? -1 : 1));
}

/**
 * Every variant with every number of objects.
 *
 * @param only - beginnings of names, such as `sprites`, `sprites/moving` or `sprites/moving/1000`
 */
export function casesOf(scenes, only = []) {
    const cases = scenes.flatMap(({ name, variants = {}, counts = [], bracket = [], isCalibration = false }) =>
        Object.entries(variants).flatMap(([variant, { params, steps, ...own }]) => {
            const [regular, more] = [own.counts ?? counts, own.bracket ?? bracket];
            const every = [...regular.map((count) => [count, false]), ...more.map((count) => [count, true])];
            return every.map(([count, isBracket]) => ({
                id: `${name}/${variant}/${count}`,
                scene: name,
                variant,
                count,
                params,
                steps,
                isBracket,
                isCalibration,
            }));
        }),
    );
    const isMeant = (id) => only.some((start) => id === start || id.startsWith(`${start}/`));
    const chosen = only.length > 0 ? cases.filter(({ id }) => isMeant(id)) : cases.filter((one) => !one.isCalibration);
    if (chosen.length === 0) throw new Error(`no written scene is called ${only.join(' or ')}`);
    return chosen;
}
