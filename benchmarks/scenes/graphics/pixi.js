// Circles, rectangles with an outline, and curves. rpixi.rs has the same with rpixi.

import { Random } from '/page/random.js';
import { SIZE } from '/page/size.js';

function colorOf(index) {
    const [red, green] = [64 + ((index * 53) % 192), 64 + ((index * 97) % 192)];
    return (red << 16) | (green << 8) | 160;
}

function draw(shape, index, step) {
    const size = 16 + ((index + step) % 8);
    const color = colorOf(index);
    switch (index % 3) {
        case 0:
            shape.circle(size / 2, size / 2, size / 2).fill(color);
            break;
        case 1:
            shape.rect(0, 0, size, size).fill(color).stroke({ width: 2, color: 0xffffff });
            break;
        default:
            shape
                .moveTo(0, size / 2)
                .bezierCurveTo(0, 0, size, 0, size, size / 2)
                .lineTo(size / 2, size)
                .closePath()
                .fill(color);
    }
}

/** After so many, the shapes, sizes and colors are the same again. */
const DIFFERENT = 192;

export function create({ PIXI, stage }, { count, params: { redraws, shared } }) {
    const random = new Random(4);
    const contexts = [];
    for (let index = 0; index < count; index++) {
        if (!shared || index < DIFFERENT) {
            const context = new PIXI.GraphicsContext();
            draw(context, index, 0);
            contexts.push(context);
        }
        const node = new PIXI.Graphics(contexts[index % contexts.length]);
        const x = random.between(0, SIZE[0]);
        const y = random.between(0, SIZE[1]);
        node.position.set(x, y);
        stage.addChild(node);
    }
    return (step) => {
        if (!redraws) return;
        for (const [index, context] of contexts.entries()) {
            context.clear();
            draw(context, index, step);
        }
    };
}
