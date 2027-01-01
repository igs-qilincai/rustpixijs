// See rpixi.rs for the same positions and speeds.

import { Random } from '../../page/random.js';
import { SIZE } from '../../page/size.js';
import { sheet } from '../../page/textures.js';

export function create({ PIXI, stage }, { count }) {
    const textures = sheet(PIXI, 16);
    const random = new Random(1);
    const container = new PIXI.ParticleContainer({ dynamicProperties: { position: true } });
    stage.addChild(container);
    const movers = [];
    for (let i = 0; i < count; i++) {
        const x = random.between(0, SIZE[0]);
        const y = random.between(0, SIZE[1]);
        const rotation = random.between(0, 6);
        const speedX = random.between(-3, 3);
        const speedY = random.between(-3, 3);
        random.between(-0.1, 0.1); // The spin draw in sprites.
        const particle = new PIXI.Particle({
            texture: textures[i % textures.length], x, y, rotation, anchorX: 0.5, anchorY: 0.5,
        });
        container.addParticle(particle);
        movers.push({ particle, x, y, speedX, speedY });
    }

    return () => {
        for (const mover of movers) {
            mover.x += mover.speedX;
            mover.y += mover.speedY;
            if (mover.x < 0 || mover.x > SIZE[0]) mover.speedX = -mover.speedX;
            if (mover.y < 0 || mover.y > SIZE[1]) mover.speedY = -mover.speedY;
            mover.particle.x = mover.x;
            mover.particle.y = mover.y;
        }
    };
}
