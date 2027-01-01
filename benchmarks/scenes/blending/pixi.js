// Sprites with another blend mode than the one before. rpixi.rs has the same with rpixi.

import { Random } from '/page/random.js';
import { SIZE } from '/page/size.js';
import { sheet, sourceOf } from '/page/textures.js';

const MODES = ['normal', 'add', 'multiply', 'screen'];
/** So large that it matters that the picture behind them is copied. */
const ADVANCED_SCALE = 8;

export async function create({ PIXI, stage }, { count, params: { moves, advanced } }) {
    const textures = sheet(PIXI, 16);
    const random = new Random(3);
    const places = [];
    const add = (index, blendMode, scale) => {
        const sprite = new PIXI.Sprite({ texture: textures[index % textures.length], anchor: 0.5, scale, blendMode });
        const place = { sprite, x: random.between(0, SIZE[0]), y: random.between(0, SIZE[1]) };
        sprite.position.set(place.x, place.y);
        stage.addChild(sprite);
        places.push(place);
    };
    if (advanced) {
        await addAdvancedModes(PIXI);
        const white = new PIXI.Texture({ source: sourceOf(PIXI, new Uint8Array(4).fill(255), 1, 1) });
        const background = new PIXI.Sprite(white);
        background.scale.set(...SIZE);
        background.tint = 0x406080;
        stage.addChild(background);
        for (let index = 0; index < count; index++) {
            add(index, 'overlay', ADVANCED_SCALE);
            add(index + 1, 'normal', 1);
        }
    } else {
        for (let index = 0; index < count; index++) add(index, MODES[index % MODES.length], 1);
    }
    return (step) => {
        if (!moves) return;
        const offset = (step % 64) - 32;
        for (const { sprite, x, y } of places) sprite.position.set(x + offset, y);
    };
}

/** What `import 'pixi.js/advanced-blend-modes'` does. The official build is a script that extends a global object. */
async function addAdvancedModes(PIXI) {
    globalThis.PIXI = { ...PIXI };
    const script = document.createElement('script');
    script.src = '/pixi/packages/advanced-blend-modes.min.js';
    await new Promise((resolve, reject) => {
        script.onload = resolve;
        script.onerror = () => reject(new Error('the advanced blend modes are missing'));
        document.head.append(script);
    });
}
