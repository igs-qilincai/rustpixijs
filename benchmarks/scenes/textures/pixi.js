// Sprites with one of many textures each. rpixi.rs has the same with rpixi.

import { Random } from '/page/random.js';
import { SIZE } from '/page/size.js';
import { singles } from '/page/textures.js';

const TEXTURES = 64;

export function create({ PIXI, stage }, { count, params: { moves } }) {
    const textures = singles(PIXI, TEXTURES);
    const random = new Random(2);
    const places = [];
    for (let index = 0; index < count; index++) {
        const sprite = new PIXI.Sprite({ texture: textures[index % textures.length], anchor: 0.5 });
        const place = { sprite, x: random.between(0, SIZE[0]), y: random.between(0, SIZE[1]) };
        sprite.position.set(place.x, place.y);
        stage.addChild(sprite);
        places.push(place);
    }
    return (step) => {
        if (!moves) return;
        const offset = (step % 64) - 32;
        for (const { sprite, x, y } of places) sprite.position.set(x + offset, y);
    };
}
