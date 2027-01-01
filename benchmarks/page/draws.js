// Counts the draw calls that reach the browser, whoever makes them.

/**
 * Has to be called before a renderer is opened. `counts` has the calls since `reset()`:
 *
 *   all         every draw call, also those of render bundles, as often as these are used
 *   indexed     those with an index buffer
 *   instanced   those with more than one instance
 *   bundled     those of render bundles
 *   passes      render passes, or with WebGL changes of the framebuffer
 */
export function countDraws() {
    const empty = () => ({ all: 0, indexed: 0, instanced: 0, bundled: 0, passes: 0 });
    const draws = {
        counts: empty(),
        reset: () => (draws.counts = empty()),
    };
    const add = (counts, { all, indexed, instanced }) => {
        counts.all += all;
        counts.indexed += indexed;
        counts.instanced += instanced;
    };
    const watch = (type, name, note) => {
        const original = type?.prototype[name];
        if (!original) return;
        type.prototype[name] = function (...args) {
            const result = original.apply(this, args);
            note.call(this, args, result);
            return result;
        };
    };
    const one = (isIndexed, instances = 1) => ({ all: 1, indexed: +isIndexed, instanced: +(instances > 1) });

    const bundles = new WeakMap();
    const inBundle = (encoder) => {
        if (!bundles.has(encoder)) bundles.set(encoder, empty());
        return bundles.get(encoder);
    };
    const { GPURenderPassEncoder, GPURenderBundleEncoder, GPUCommandEncoder, WebGL2RenderingContext } = globalThis;
    for (const [type, countsOf] of [
        [GPURenderPassEncoder, () => draws.counts],
        [GPURenderBundleEncoder, inBundle],
    ]) {
        watch(type, 'draw', function ([, instances]) { add(countsOf(this), one(false, instances)); });
        watch(type, 'drawIndexed', function ([, instances]) { add(countsOf(this), one(true, instances)); });
        // How many instances these have is only known to the GPU.
        watch(type, 'drawIndirect', function () { add(countsOf(this), one(false)); });
        watch(type, 'drawIndexedIndirect', function () { add(countsOf(this), one(true)); });
    }
    watch(GPURenderBundleEncoder, 'finish', function (_, bundle) { bundles.set(bundle, inBundle(this)); });
    watch(GPURenderPassEncoder, 'executeBundles', ([list]) => {
        for (const bundle of list) {
            const counts = bundles.get(bundle) ?? empty();
            add(draws.counts, counts);
            draws.counts.bundled += counts.all;
        }
    });
    watch(GPUCommandEncoder, 'beginRenderPass', () => draws.counts.passes++);

    const gl = WebGL2RenderingContext;
    watch(gl, 'drawArrays', () => add(draws.counts, one(false)));
    watch(gl, 'drawElements', () => add(draws.counts, one(true)));
    watch(gl, 'drawRangeElements', () => add(draws.counts, one(true)));
    watch(gl, 'drawArraysInstanced', ([, , , instances]) => add(draws.counts, one(false, instances)));
    watch(gl, 'drawElementsInstanced', ([, , , , instances]) => add(draws.counts, one(true, instances)));
    watch(gl, 'bindFramebuffer', () => draws.counts.passes++);
    const extended = new WeakSet();
    watch(gl, 'getExtension', (_, extension) => {
        if (!extension || extended.has(extension)) return;
        extended.add(extension);
        for (const name in extension) {
            const original = extension[name];
            if (typeof original !== 'function' || !/^(multiD|d)raw(Arrays|Elements)/.test(name)) continue;
            extension[name] = function (...args) {
                // The last argument of these says how many there are in one.
                const all = name.startsWith('multi') ? args.at(-1) : 1;
                add(draws.counts, { all, indexed: name.includes('Elements') ? all : 0, instanced: name.includes('Instanced') ? all : 0 });
                return original.apply(this, args);
            };
        }
    });
    return draws;
}
