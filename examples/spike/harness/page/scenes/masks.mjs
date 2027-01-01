// Masks of all kinds. src/live/masks.rs has the same with rpixi.

const WIDTH = 1024;
const HEIGHT = 768;
const COLUMNS = 4;
const SIDE = 8;

export const CASES = {
    'rectangles on 200 containers': { shape: 'rect', nodes: 200, sprites: 16 },
    'circles on 200 containers': { shape: 'circle', nodes: 200, sprites: 16 },
    'circles on 200 containers, still': { shape: 'circle', nodes: 200, sprites: 16, moves: 'nothing' },
    'circles that move over 200 containers': { shape: 'circle', nodes: 200, sprites: 16, moves: 'masks' },
    'inverse circles on 200 containers': { shape: 'circle', nodes: 200, sprites: 16, inverse: true },
    'circles nested 4 times on 50 containers': { shape: 'circle', nodes: 50, sprites: 16, depth: 4 },
    'rectangles nested 4 times on 50 containers': { shape: 'rect', nodes: 50, sprites: 16, depth: 4 },
    'sprites on 200 containers': { shape: 'sprite', nodes: 200, sprites: 16 },
    'one circle around 10000 sprites': { shape: 'circle', nodes: 1, sprites: 10000 },
};

const positionX = (index, step) => (index * 37 + step) % (WIDTH - COLUMNS * SIDE);
const positionY = (index) => (index * 53) % (HEIGHT - COLUMNS * SIDE);

function createMask(PIXI, shape, texture) {
    if (shape === 'sprite') {
        const sprite = new PIXI.Sprite(texture);
        sprite.setSize(28, 28);
        return sprite;
    }
    const graphics = new PIXI.Graphics();
    return (shape === 'rect' ? graphics.rect(0, 0, 28, 28) : graphics.circle(14, 14, 14)).fill(0xffffff);
}

export async function create({ PIXI, root }, options) {
    const { shape, nodes, sprites, depth = 1, moves = 'nodes', inverse = false } = options;
    const resource = new Uint8Array(SIDE * SIDE * 4);
    for (let offset = 0; offset < resource.length; offset += 4) resource.set([255, 160, 64, 255], offset);
    const image = { resource, width: SIDE, height: SIDE, format: 'rgba8unorm' };
    const texture = new PIXI.Texture({ source: new PIXI.BufferImageSource(image) });

    const background = root.addChild(new PIXI.Sprite(texture));
    background.setSize(WIDTH, HEIGHT);
    background.tint = 0x4080ff;
    const all = [];
    const masks = [];
    for (let count = 0; count < nodes; count++) {
        const node = root.addChild(new PIXI.Container());
        let inner = node;
        for (let level = 0; level < depth; level++) {
            const mask = node.addChild(createMask(PIXI, shape, texture));
            mask.position.set(level, level);
            const user = inner.addChild(new PIXI.Container());
            user.setMask({ mask, inverse });
            masks.push(mask);
            inner = user;
        }
        for (let index = 0; index < sprites; index++) {
            const sprite = inner.addChild(new PIXI.Sprite(texture));
            const place = index % (COLUMNS * COLUMNS);
            sprite.position.set((place % COLUMNS) * SIDE, Math.floor(place / COLUMNS) * SIDE);
            sprite.tint = [((index * 7) & 255) / 255, 1, 1];
        }
        node.position.set(positionX(count, 0), positionY(count));
        all.push(node);
    }
    return (step) => {
        if (moves === 'nodes') {
            all.forEach((node, index) => node.position.set(positionX(index, step), positionY(index)));
        } else if (moves === 'masks') {
            masks.forEach((mask, index) => mask.position.set((index + step) % 16, 0));
        }
    };
}
