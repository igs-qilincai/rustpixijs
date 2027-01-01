// Half transparent sprites, each almost as large as the picture. rpixi.rs has the same with rpixi.

import { SIZE } from '/page/size.js';
import { sourceOf } from '/page/textures.js';

export function create({ PIXI, stage }, { count }) {
    const texture = new PIXI.Texture({ source: sourceOf(PIXI, new Uint8Array(4).fill(255), 1, 1) });
    for (let index = 0; index < count; index++) {
        const sprite = new PIXI.Sprite(texture);
        sprite.scale.set(SIZE[0] - 20, SIZE[1] - 20);
        sprite.position.set(10, 10);
        sprite.alpha = 0.1;
        sprite.tint = [((index * 40) % 256) / 255, 128 / 255, 1];
        stage.addChild(sprite);
    }
    return () => {};
}
