// Serves 'pixi.js/gif' and the like. The npm package has no single module for them, only scripts that extend a
// global object. The query names the package.

import * as PIXI from '/reference/npm/pixi.js/dist/pixi.min.mjs';

export async function load(name) {
    globalThis.PIXI ??= { ...PIXI };
    const response = await fetch(`/reference/npm/pixi.js/dist/packages/${name}.min.js`);
    if (!response.ok) throw new Error(`pixi.js/${name} is missing`);
    (0, eval)(await response.text());
    return globalThis.PIXI;
}
