// Movements of the pointer over a grid of interactive nodes. rpixi.rs has the same with rpixi, and input.js moves the
// pointer for both.

import { SIZE } from '/page/size.js';
import { sourceOf } from '/page/textures.js';

const COLUMNS = 125;

export function create({ PIXI, renderer, stage }, { count, params: { setup } }) {
    const texture = new PIXI.Texture({ source: sourceOf(PIXI, new Uint8Array(4).fill(255), 1, 1) });
    let calls = 0;
    let place = { x: 0, y: 0 };

    const rows = Math.ceil(count / COLUMNS);
    const [width, height] = [Math.floor(SIZE[0] / COLUMNS), Math.floor(SIZE[1] / rows)];
    for (let index = 0; index < count; index++) {
        const node = new PIXI.Sprite({ texture, eventMode: 'static' });
        node.position.set((index % COLUMNS) * width, Math.floor(index / COLUMNS) * height);
        node.scale.set(width - 2, height - 2);
        node.tint = [64 / 255, ((index * 5) % 256) / 255, 128 / 255];
        stage.addChild(node);
        if (setup === 'hover') {
            for (const [kind, alpha] of [['pointerover', 0.5], ['pointerout', 1]]) {
                node.on(kind, () => {
                    calls++;
                    node.alpha = alpha;
                });
            }
        }
        if (setup === 'global') node.on('globalpointermove', () => calls++);
    }

    const marker = new PIXI.Sprite({ texture, eventMode: 'none' });
    stage.addChild(marker);
    stage.eventMode = 'static';
    stage.on('pointermove', ({ global }) => {
        calls++;
        place = { x: global.x, y: global.y };
    });
    // The pointer is always over what was drawn last into the screen.
    renderer.render(stage);
    return () => {
        // Shows where the pointer was last, and by its size how often a listener was called.
        marker.position.set(place.x, place.y);
        // 10,000 calls, and twice as many, must not look like none. 17 does not divide that number.
        marker.scale.set(10 + (calls % 17));
    };
}
