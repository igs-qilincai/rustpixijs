// Containers with filters. rpixi.rs has the same with rpixi.

import { Random } from '../../page/random.js';
import { SIZE } from '../../page/size.js';
import { sheet } from '../../page/textures.js';

const COLUMNS = 5;
const ROWS = 4;
/** From one sprite to the next. */
const STEP = 20;
/** How far the containers move to each side. */
const REACH = 32;

export function create({ PIXI, stage }, { count, params: { filters, maskRadius } }) {
    const textures = sheet(PIXI, 16);
    const size = [COLUMNS * STEP, ROWS * STEP];
    const circle = maskRadius == null
        ? undefined
        : new PIXI.GraphicsContext().circle(size[0] / 2, size[1] / 2, maskRadius).fill(0xffffff);
    const blur = new PIXI.BlurFilter({ strength: 4 });
    const colored = (index) => {
        const filter = new PIXI.ColorMatrixFilter();
        filter.hue((index * 36 + 36) % 360, false);
        return filter;
    };
    const random = new Random(4);
    const places = [];
    for (let index = 0; index < count; index++) {
        const container = new PIXI.Container();
        for (let i = 0; i < COLUMNS * ROWS; i++) {
            const sprite = new PIXI.Sprite({ texture: textures[i % textures.length], anchor: 0.5 });
            sprite.position.set(((i % COLUMNS) + 0.5) * STEP, (Math.floor(i / COLUMNS) + 0.5) * STEP);
            container.addChild(sprite);
        }
        container.filterArea = new PIXI.Rectangle(0, 0, ...size);
        container.filters = filters.map((name) => ({ blur: () => blur, color: () => colored(index) })[name]());
        if (circle) container.mask = container.addChild(new PIXI.Graphics(circle));
        const x = random.between(REACH, SIZE[0] - size[0] - REACH);
        const y = random.between(0, SIZE[1] - size[1]);
        container.position.set(x, y);
        stage.addChild(container);
        places.push({ container, x, y });
    }
    return (step) => {
        const offset = (step % (2 * REACH)) - REACH;
        for (const { container, x, y } of places) container.position.set(x + offset, y);
    };
}
