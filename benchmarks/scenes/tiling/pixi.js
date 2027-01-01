// See rpixi.rs for the same alternating whole textures and atlas frames.

import { Random } from '../../page/random.js';
import { SIZE } from '../../page/size.js';
import { sheet, singles, SIDE } from '../../page/textures.js';

export function create({ PIXI, stage }, { count, params: { scrolling } }) {
    const textures = [singles(PIXI, 1)[0], sheet(PIXI, 1)[0]];
    const random = new Random(13);
    const sprites = [];
    for (let i = 0; i < count; i++) {
        const sprite = new PIXI.TilingSprite({ texture: textures[i % 2], width: 200, height: 100 });
        sprite.position.set(Math.floor(random.between(0, SIZE[0] - 200)), Math.floor(random.between(0, SIZE[1] - 100)));
        stage.addChild(sprite);
        sprites.push(sprite);
    }
    return (step) => {
        if (!scrolling) return;
        const x = step % SIDE;
        const y = (2 * x) % SIDE;
        for (const sprite of sprites) sprite.tilePosition.set(x, y);
    };
}
