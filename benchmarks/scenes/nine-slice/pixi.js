// See rpixi.rs for the same panels in rpixi.

import { Random } from '../../page/random.js';
import { SIZE } from '../../page/size.js';
import { singles } from '../../page/textures.js';

function resize(panel, i) {
    panel.setSize(18 + Math.abs((i % 64) - 32), 14 + Math.abs((i % 32) - 16));
}

export function create({ PIXI, stage }, { count, params: { resizes } }) {
    const [texture] = singles(PIXI, 1);
    const random = new Random(13);
    const panels = [];
    for (let i = 0; i < count; i++) {
        const panel = new PIXI.NineSliceSprite({ texture, leftWidth: 4, topHeight: 4, rightWidth: 4, bottomHeight: 4 });
        panel.position.set(Math.floor(random.between(0, SIZE[0] - 50)), Math.floor(random.between(0, SIZE[1] - 30)));
        resize(panel, i);
        stage.addChild(panel);
        panels.push(panel);
    }
    return (step) => {
        if (!resizes) return;
        for (let i = 0; i < panels.length; i++) resize(panels[i], i + step);
    };
}
