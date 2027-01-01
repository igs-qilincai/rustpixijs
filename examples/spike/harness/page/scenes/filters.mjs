// Filters, blend modes that read the backdrop, and cacheAsTexture. src/live/filters.rs has the same with rpixi.

const WIDTH = 1024;
const HEIGHT = 768;
const COLUMNS = 10;
const SIDE = 8;

export const CASES = {
    'one on each of 200 sprites': { effect: 'hue', nodes: 200, sprites: 1 },
    'stacks of 5 on 20 containers': { effect: 'stack', nodes: 20, sprites: 100 },
    'blur of 20 containers': { effect: 'blur', nodes: 20, sprites: 100 },
    'difference, 200 sprites': { effect: 'difference', nodes: 200, sprites: 1 },
    'caches of 200 containers': { effect: 'cache', nodes: 200, sprites: 100 },
    'caches of 20 containers, always new': { effect: 'cache', nodes: 20, sprites: 100, update: true },
    'none on 200 containers': { effect: 'none', nodes: 200, sprites: 100 },
};

const positionX = (index, step) => (index * 37 + step) % (WIDTH - COLUMNS * SIDE);
const positionY = (index) => (index * 53) % (HEIGHT - COLUMNS * SIDE);

function createFilters(PIXI, name) {
    const hue = (degrees) => {
        const filter = new PIXI.ColorMatrixFilter();
        filter.hue(degrees, false);
        return filter;
    };
    const filters = {
        hue: () => [hue(90)],
        stack: () => [
            new PIXI.AlphaFilter({ alpha: 0.9 }),
            hue(90),
            new PIXI.NoiseFilter({ noise: 0.2, seed: 0.5 }),
            hue(45),
            new PIXI.AlphaFilter({ alpha: 0.9 }),
        ],
        blur: () => [new PIXI.BlurFilter({ strength: 8 })],
    };
    return filters[name]?.();
}

/** The bundle with the blend modes looks for a global PixiJS, and adds to it. */
async function addBlendModes(PIXI) {
    globalThis.PIXI = { ...PIXI };
    const script = Object.assign(document.createElement('script'), { src: '/pixi/packages/advanced-blend-modes.min.js' });
    const loaded = new Promise((resolve, reject) => Object.assign(script, { onload: resolve, onerror: reject }));
    document.head.append(script);
    await loaded;
}

export async function create({ PIXI, renderer, root }, { effect, nodes, sprites, update }) {
    if (effect === 'difference') {
        await addBlendModes(PIXI);
        // Without it, PixiJS leaves these modes out on WebGL.
        if (renderer.backBuffer) renderer.backBuffer.useBackBuffer = true;
    }
    const resource = new Uint8Array(SIDE * SIDE * 4);
    for (let offset = 0; offset < resource.length; offset += 4) resource.set([255, 160, 64, 255], offset);
    const image = { resource, width: SIDE, height: SIDE, format: 'rgba8unorm' };
    const texture = new PIXI.Texture({ source: new PIXI.BufferImageSource(image) });
    const filters = createFilters(PIXI, effect);

    const background = root.addChild(new PIXI.Sprite(texture));
    background.setSize(WIDTH, HEIGHT);
    background.tint = 0x4080ff;
    const all = [];
    for (let count = 0; count < nodes; count++) {
        const node = new PIXI.Container();
        for (let index = 0; index < sprites; index++) {
            const sprite = node.addChild(new PIXI.Sprite(texture));
            sprite.position.set((index % COLUMNS) * SIDE, Math.floor(index / COLUMNS) * SIDE);
            sprite.tint = [((index * 7) & 255) / 255, 1, 1];
            if (effect === 'difference') sprite.blendMode = 'difference';
        }
        if (effect === 'cache') node.cacheAsTexture(true);
        if (filters) node.filters = filters;
        all.push(root.addChild(node));
    }
    const change = (step) =>
        all.forEach((node, index) => {
            node.position.set(positionX(index, step), positionY(index));
            if (update) node.updateCacheTexture();
        });
    change(0);
    return change;
}
