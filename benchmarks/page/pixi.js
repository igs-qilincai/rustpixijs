// The side of PixiJS: the official production build, set up like the application of rpixi in src/scene.rs.

import { SIZE } from './size.js';

const BLACK = [0, 0, 0, 1];

export async function open(canvas, { backend, scene, count, params, metric, antialias = false }, files) {
    const PIXI = await import('/pixi/pixi.min.mjs');
    // The official runtime registers its render pipes when it loads, before renderer creation.
    if (scene === 'spine') await import('@esotericsoftware/spine-pixi-v8');
    // Nothing runs on a clock of its own between the frames, as with rpixi.
    PIXI.Ticker.system.autoStart = false;
    PIXI.Ticker.system.stop();
    const renderer = await PIXI.autoDetectRenderer({
        canvas,
        width: SIZE[0],
        height: SIZE[1],
        preference: backend === 'webgpu' ? 'webgpu' : 'webgl',
        preferWebGLVersion: 2,
        gcActive: metric === 'picture',
        // WebGL needs it for advanced blend modes, also where it is not used, as in a texture.
        useBackBuffer: params?.useBackBuffer ?? false,
    });
    const isRight =
        backend === 'webgpu'
            ? renderer.type === PIXI.RendererType.WEBGPU
            : renderer.gl instanceof WebGL2RenderingContext;
    if (!isRight) throw new Error(`PixiJS uses ${renderer.name}, not ${backend}`);

    // The format that rpixi has for textures. The one that PixiJS would take only differs in the order of the channels.
    const target = PIXI.RenderTexture.create({ width: SIZE[0], height: SIZE[1], antialias, format: 'rgba8unorm' });
    const stage = new PIXI.Container();
    const { create } = await import(`/scenes/${scene}/pixi.js`);
    const content = await create({ PIXI, renderer, stage }, { count, params, files });
    return {
        change: typeof content === 'function' ? content : content.change,
        blocks: () => content.blocks?.() ?? [],
        draw: () => renderer.render({ container: stage, target, clearColor: BLACK }),
        read: () => renderer.extract.pixels({ target }).pixels,
        info: {
            scheduledGc: renderer.gc.enabled,
            version: PIXI.VERSION,
            texturesPerBatch: renderer.limits.maxBatchableTextures,
        },
    };
}
