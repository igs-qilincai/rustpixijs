// Containers in containers, each with a sprite. rpixi.rs has the same with rpixi.

import { Random } from '/page/random.js';
import { SIZE } from '/page/size.js';
import { sheet } from '/page/textures.js';

const DEPTH = 50;

/** Between -0.05 and 0.05, so that chains bend but do not curl up. */
const rotation = (index, step) => ((index * 7 + step) % 33) / 320 - 0.05;

export function create({ PIXI, stage }, { count, params: { percent } }) {
    const textures = sheet(PIXI, 16);
    const random = new Random(3);
    const containers = [];
    let parent = stage;
    for (let index = 0; index < count; index++) {
        const container = new PIXI.Container();
        if (index % DEPTH === 0) {
            parent = stage;
            const x = random.between(0, SIZE[0] - 250);
            const y = random.between(0, SIZE[1]);
            container.position.set(x, y);
        } else {
            container.position.set(5, 0);
        }
        container.rotation = rotation(index, 0);
        container.addChild(new PIXI.Sprite(textures[index % textures.length]));
        parent.addChild(container);
        containers.push(container);
        parent = container;
    }
    // Spread over the whole tree, and others in every frame.
    const every = 100 / percent;
    return (step) => {
        for (let index = step % every; index < containers.length; index += every) {
            containers[index].rotation = rotation(index, step);
        }
    };
}
