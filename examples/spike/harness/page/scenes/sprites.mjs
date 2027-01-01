// Many sprites. src/live/sprites.rs has the same with rpixi.

const WIDTH = 1024;
const HEIGHT = 768;
const COLUMNS = 8;
const PART = 16;

const MANY = { sprites: 100_000, change: 'nothing' };
const CHANGING = { sprites: 10_000, change: 'textures' };
const SOURCES = { ...CHANGING, textures: 16 };
const ATLAS = { ...CHANGING, textures: 64, atlas: true };
export const CASES = {
    'static, 64 textures': { ...MANY, textures: 64 },
    'static, blend modes in turn': { ...MANY, sprites: 10_000, textures: 1, blendRun: 1 },
    'static, 2 textures per batch': { ...MANY, sprites: 10_000, textures: 2, blendRun: 2 },
    'static, 1000 render groups': { ...MANY, textures: 1, groups: 1000 },
    'all move, 64 textures': { ...MANY, textures: 64, change: 'positions' },
    'other source': SOURCES,
    'other source, each its own': { ...SOURCES, spread: true },
    'other part of an atlas': ATLAS,
    'other part of an atlas, each its own': { ...ATLAS, spread: true },
    'other source, same size': { ...SOURCES, sized: true },
    'other source, same size, each its own': { ...SOURCES, sized: true, spread: true },
};

const color = (index) => [(index * 4) & 255, (255 - index * 3) & 255, 128, 255];
const positionX = (index, step) => (index * 7 + step) % WIDTH;
const positionY = (index) => (index * 13 + Math.floor(index / 97)) % HEIGHT;

function createTextures(PIXI, { textures, atlas, change }) {
    const image = (width, height, pixel) => {
        const resource = new Uint8Array(width * height * 4);
        for (let index = 0; index < width * height; index++) resource.set(pixel(index), index * 4);
        return new PIXI.BufferImageSource({ resource, width, height });
    };
    const list = Array.from({ length: textures }, (_, index) => index);
    if (!atlas) {
        return list.map((index) => {
            const side = change === 'textures' && index % 2 === 1 ? 16 : 8;
            return new PIXI.Texture({ source: image(side, side, () => color(index)) });
        });
    }
    const width = COLUMNS * PART;
    const part = (index) => Math.floor((index % width) / PART) + Math.floor(index / width / PART) * COLUMNS;
    const source = image(width, Math.ceil(textures / COLUMNS) * PART, (index) => color(part(index)));
    return list.map((index) => {
        const frame = new PIXI.Rectangle((index % COLUMNS) * PART, Math.floor(index / COLUMNS) * PART, PART, PART);
        return new PIXI.Texture({ source, frame });
    });
}

export function create({ PIXI, root }, options) {
    const { sprites, blendRun = Infinity, groups = 1, change, spread, sized } = options;
    const textures = createTextures(PIXI, options);
    const all = [];
    for (let group = 0; group < groups; group++) {
        const parent = groups > 1 ? root.addChild(new PIXI.Container({ isRenderGroup: true })) : root;
        for (let count = 0; count < Math.floor(sprites / groups); count++) {
            const index = all.length;
            const sprite = new PIXI.Sprite(textures[index % textures.length]);
            sprite.position.set(positionX(index, 0), positionY(index));
            if (Math.floor(index / blendRun) % 2 === 1) sprite.blendMode = 'add';
            if (sized) sprite.setSize(10, 12);
            all.push(parent.addChild(sprite));
        }
    }
    const changes = {
        nothing() {},
        positions: (step) => all.forEach((sprite, index) => (sprite.x = positionX(index, step))),
        textures: (step) =>
            all.forEach((sprite, index) => (sprite.texture = textures[((spread ? index : 0) + step) % textures.length])),
    };
    return changes[change];
}
