// Run only the public GSAP API. Keep the package and all generated traces out of the repository.
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { join } from 'node:path';

const require = createRequire(import.meta.url);
const { gsap } = require(join(process.argv[2], 'dist', 'gsap.min.js'));
assert.equal(gsap.version, '3.14.2');
gsap.ticker.sleep();

function curves() {
    const names = ['none', 'power1.out', 'power2.out', 'power3', 'power4', 'power1.inOut',
        'power2.inOut', 'power3.inOut', 'sine.out', 'sine.inOut', 'back', 'back.out(2)',
        'back.inOut(1.2)', 'elastic.out', 'expo.out'];
    const functions = names.map(name => gsap.parseEase(name));
    return Array.from({length: 421}, (_, i) => functions.map(f => f(i / 420)));
}

function clips() {
    const boxes = Array.from({length: 4}, () => ({ x: 0, y: 0 }));
    const frames = gsap.to(boxes, {
        paused: true, duration: 5, stagger: 0.2, x: Math.PI, yoyo: true, repeat: -1, ease: 'elastic',
        keyframes: { y: [0,80,-10,30,0], ease: 'none', easeEach: 'power2.inOut' },
    });
    const dot = { opacity: 0 };
    const pulse = gsap.to(dot, {
        paused: true, duration: 0.65, opacity: 1, repeat: 3, repeatDelay: 0.15,
        yoyo: true, ease: 'sine.inOut',
    });
    const bullets = Array.from({length: 40}, () => ({ opacity:0 }));
    const volley = gsap.to(bullets, {
        paused: true, duration: 0.25, opacity: 1, stagger: { amount: 5.3 },
    });
    return Array.from({length: 721}, (_, i) => {
        const seconds = i / 60;
        frames.totalTime(seconds);
        pulse.totalTime(seconds);
        volley.totalTime(seconds);
        return [...boxes.flatMap(({x,y}) => [x,y]), pulse.time(), pulse.iteration(), dot.opacity,
            ...bullets.map(b => b.opacity)];
    });
}

function choices() {
    const original = Math.random;
    let seed = 7;
    try {
        return Array.from({length: 1000}, () => {
            seed = (Math.imul(seed,1664525) + 1013904223) >>> 0;
            Math.random = () => seed / 4294967296;
            const pick = gsap.utils.random;
            return [Math.random(),pick(15,30,1),pick(0.3,1),pick(-80,80),pick(600,850),pick([4,6,8,10])];
        });
    } finally { Math.random = original; }
}

try {
    const trace = { curves, clips, choices }[process.argv[3]]();
    process.stdout.write(JSON.stringify(trace));
} finally { gsap.ticker.sleep(); }
