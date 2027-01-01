// One mask per moving container. rpixi.rs has the same with rpixi.

import { Random } from '../../page/random.js';
import { SIZE } from '../../page/size.js';
import { sheet, sourceOf } from '../../page/textures.js';

const COLUMNS = 5;
const ROWS = 2;
const STEP = 20;
const WIDTH = COLUMNS * STEP;
const HEIGHT = ROWS * STEP;
const REACH = 32;

/** The default mask channel is red. Keep alpha opaque so the mask has the same bytes before and after upload. */
function softEdges(PIXI) {
    const pixels = new Uint8Array(WIDTH * HEIGHT * 4);
    for (let y = 0; y < HEIGHT; y++) {
        for (let x = 0; x < WIDTH; x++) {
            const distance = Math.min(x, WIDTH - x - 1, y, HEIGHT - y - 1);
            const value = Math.min(255, distance * 16);
            pixels.set([value, value, value, 255], (y * WIDTH + x) * 4);
        }
    }
    return new PIXI.Texture({ source: sourceOf(PIXI, pixels, WIDTH, HEIGHT) });
}

/** Every mask has its own transform. All share the same drawing or texture. */
function masks(PIXI, kind) {
    if (kind === 'sprite') {
        const texture = softEdges(PIXI);
        return () => new PIXI.Sprite(texture);
    }
    const shape = new PIXI.GraphicsContext();
    if (kind === 'rectangle') shape.rect(12, 6, 76, 28).fill(0xffffff);
    else if (kind === 'circle') shape.circle(WIDTH / 2, HEIGHT / 2, 30).fill(0xffffff);
    else throw new Error(`unknown mask ${kind}`);
    return () => new PIXI.Graphics(shape);
}

export function create({ PIXI, stage }, { count, params: { mask } }) {
    const textures = sheet(PIXI, COLUMNS * ROWS);
    const makeMask = masks(PIXI, mask);
    const random = new Random(5);
    const places = [];
    for (let index = 0; index < count; index++) {
        const container = new PIXI.Container();
        for (const [i, texture] of textures.entries()) {
            const sprite = new PIXI.Sprite({ texture, anchor: 0.5 });
            sprite.position.set(((i % COLUMNS) + 0.5) * STEP, (Math.floor(i / COLUMNS) + 0.5) * STEP);
            container.addChild(sprite);
        }
        container.mask = container.addChild(makeMask());
        const x = Math.floor(random.between(REACH, SIZE[0] - WIDTH - REACH));
        const y = Math.floor(random.between(0, SIZE[1] - HEIGHT));
        container.position.set(x, y);
        stage.addChild(container);
        places.push({ container, x, y });
    }
    return (step) => {
        const offset = (step % (2 * REACH)) - REACH;
        for (const { container, x, y } of places) container.position.set(x + offset, y);
    };
}
