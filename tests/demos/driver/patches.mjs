// Corrections of demos that cannot work on WebGPU as they are. They only rename things, demos.toml lists them, and only
// the WebGPU side of PixiJS gets them. WebGL always runs the original files.

/** Replaces what the patch lists, and fails unless the file still contains it exactly as often as expected. */
export function applyPatch({ file, replace }, text) {
    for (const { from, to, count } of replace) {
        const found = text.split(from).length - 1;
        if (found !== count) {
            throw new Error(`${file} contains ${JSON.stringify(from)} ${found} times instead of ${count}`);
        }
        text = text.replaceAll(from, () => to);
    }
    return text;
}
