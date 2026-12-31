import { existsSync } from 'node:fs';
import { join, resolve } from 'node:path';

import { ROOT, UPSTREAM } from '../../visual/driver/tools.mjs';

export { ROOT };
export const HERE = resolve(import.meta.dirname, '..');
export const REFERENCE = resolve(UPSTREAM, '..');
/** Pictures, converted fonts and reports. */
export const OUTPUT = join(ROOT, 'target/demos');

export function requireReference() {
    for (const part of ['pixijs', 'pixijs-site', 'fonts', 'npm']) {
        if (!existsSync(join(REFERENCE, part))) {
            throw new Error(`${part} is missing in the reference directory; run scripts/fetch-reference.sh`);
        }
    }
}
