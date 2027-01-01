import { join, resolve } from 'node:path';

import { ROOT, UPSTREAM } from '../../tests/visual/driver/tools.mjs';

export { ROOT };
export const HERE = resolve(import.meta.dirname, '..');
export const REFERENCE = resolve(UPSTREAM, '..');
/** Packages with their official builds. */
export const NPM = join(REFERENCE, 'npm');
/** The production build, which the measurements use. */
export const PIXI = join(NPM, 'pixi.js/dist');
/** Builds, raw data and reports. */
export const OUTPUT = join(ROOT, 'target/benchmarks');
