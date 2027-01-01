// Many sprites with pictures of one sheet. rpixi.rs has the same with rpixi.

import { Random } from '/page/random.js';
import { SIZE } from '/page/size.js';
import { sheet } from '/page/textures.js';

export function create({ PIXI, stage }, { count, params: { moves } }) {
    const textures = sheet(PIXI, 16);
    const random = new Random(1);
    const movers = [];
    for (let index = 0; index < count; index++) {
        const sprite = new PIXI.Sprite({ texture: textures[index % textures.length], anchor: 0.5 });
        const mover = {
            sprite,
            x: random.between(0, SIZE[0]),
            y: random.between(0, SIZE[1]),
            rotation: random.between(0, 6),
            speedX: random.between(-3, 3),
            speedY: random.between(-3, 3),
            spin: random.between(-0.1, 0.1),
        };
        place(mover);
        stage.addChild(sprite);
        movers.push(mover);
    }
    return () => {
        if (!moves) return;
        for (const mover of movers) {
            mover.x += mover.speedX;
            mover.y += mover.speedY;
            mover.rotation += mover.spin;
            if (mover.x < 0 || mover.x > SIZE[0]) mover.speedX = -mover.speedX;
            if (mover.y < 0 || mover.y > SIZE[1]) mover.speedY = -mover.speedY;
            place(mover);
        }
    };
}

function place({ sprite, x, y, rotation }) {
    sprite.position.set(x, y);
    sprite.rotation = rotation;
}
