import assert from 'node:assert/strict';
import { test } from 'node:test';
import { casesOf, readScenes } from '../driver/cases.mjs';
import { create } from '../scenes/particles/pixi.js';
import { Random } from '../page/random.js';
import { SIZE } from '../page/size.js';

class Options {
    constructor(options) { Object.assign(this, options); }
}

class Container extends Options {
    particles = [];
    addParticle(p) { this.particles.push(p); }
}

test('particles share one sheet and follow the same positions and speeds as sprites', () => {
    const cases = casesOf(readScenes(), ['particles']);
    assert.deepEqual(cases.map((c) => c.count), [10000, 100000, 500000, 1000000]);
    assert.deepEqual(cases.map((c) => c.isBracket), [false, false, false, true]);
    const PIXI = {
        ParticleContainer: Container, Particle: Options, BufferImageSource: Options, Texture: Options, Rectangle: class {},
    };
    const groups = [];
    const stage = { addChild: (node) => groups.push(node) };
    const change = create({ PIXI, stage }, { count: 32 });
    assert.equal(groups.length, 1);
    const [{ particles, dynamicProperties }] = groups;
    assert.deepEqual(dynamicProperties, { position: true });
    assert.equal(particles.length, 32);
    const random = new Random(1);
    for (let i = 0; i < particles.length; i++) {
        const p = particles[i];
        assert.equal(p.texture, particles[i % 16].texture);
        assert.equal(p.texture.source, particles[0].texture.source);
        assert.equal(p.anchorX, 0.5);
        assert.equal(p.anchorY, 0.5);
        assert.equal(p.x, random.between(0, SIZE[0]));
        assert.equal(p.y, random.between(0, SIZE[1]));
        assert.equal(p.rotation, random.between(0, 6));
        p.vx = random.between(-3, 3);
        p.vy = random.between(-3, 3);
        random.between(-0.1, 0.1);
    }
    const expected = particles.map((p) => ({ ...p }));
    for (let step = 0; step < 512; step++) {
        change();
        for (const [i, p] of expected.entries()) {
            p.x += p.vx;
            p.y += p.vy;
            if (p.x < 0 || p.x > SIZE[0]) p.vx *= -1;
            if (p.y < 0 || p.y > SIZE[1]) p.vy *= -1;
            assert.equal(particles[i].x, p.x);
            assert.equal(particles[i].y, p.y);
            assert.equal(particles[i].rotation, p.rotation);
        }
    }
});
