// Run only the public GSAP API. Keep the package and all generated traces out of the repository.
import assert from 'node:assert/strict';
import { createRequire } from 'node:module';
import { join } from 'node:path';

const require = createRequire(import.meta.url);
const plugins = ['particles','flings'].includes(process.argv[3]);
const pixi = plugins ? await import(join(process.argv[2], '../pixi.js/dist/pixi.min.mjs')) : null;
if (plugins) globalThis.window = {};
// Keep the root timeline at time zero until the test advances it.
Date.now = () => 100000;
const { gsap } = require(join(process.argv[2], 'dist', 'gsap.min.js'));
assert.equal(gsap.version, '3.14.2');
if (plugins) {
    const load = name => require(join(process.argv[2], 'dist', name + '.min.js'))[name];
    const scale = load('PixiPlugin');
    gsap.registerPlugin(load('Physics2DPlugin'), scale, load('InertiaPlugin'));
    scale.registerPIXI(pixi);
}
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

function sequence() {
    const object = { x:6, width:11, rotation:0, y:2, opacity:1 };
    const events = [];
    const track = gsap.timeline({ paused:true, defaults:{duration:0.6,ease:'sine.inOut'},
        onComplete(){ events.push(5); } });
    track.to(object,{x:24,delay:0.1,onComplete(){events.push(1);} });
    track.addLabel('turn','+=0.2');
    track.to(object,{x:48,ease:'back.out(2)'},'turn');
    track.to(object,{rotation:90,duration:0.35,ease:'power3'},'<');
    track.fromTo(object,{width:-2},{width:10,duration:0.5,immediateRender:false},'turn+=0.15');
    track.call(()=>events.push(2),[], 'turn+=0.25');
    track.set(object,{opacity:0.75}, '+=0.15');
    track.to(object,{y:()=>object.x,duration:0.2,repeat:3,yoyo:true,ease:'power1.inOut'});
    const child = gsap.timeline();
    child.to(object,{x:1,duration:0.8,ease:'expo.out',onComplete(){ events.push(3); }});
    child.to(object,{rotation:-30,duration:0.45,ease:'elastic'});
    track.add(child,'+=0.2');
    track.call(()=>events.push(4));
    return Array.from({length:300}, (_,i)=>{
        track.totalTime((i+1)/60, false);
        return [track.duration(),object.x,object.y,object.rotation,object.width,object.opacity,...events];
    });
}

function repeating() {
    const object = {x:2,y:9};
    const loop = gsap.timeline({paused:true, repeat:3, repeatDelay:0.15});
    loop.fromTo(object,{x:-3},{x:20,ease:'none',duration:0.4,immediateRender:false},0.15);
    loop.to(object,{y:2,duration:0.25,ease:'power2.inOut'});
    const spin = {angle:0,z:0};
    const yoyo = gsap.timeline({paused:true,repeat:-1,yoyo:true, repeatDelay:0.2});
    yoyo.to(spin,{angle:45,ease:'none',duration:0.4});
    yoyo.to(spin,{angle:90, z:5,ease:'power2.out',duration:0.3});
    return Array.from({length:300}, (_,i)=>{
        const seconds=(i+1)/60;
        loop.totalTime(seconds,false);
        yoyo.totalTime(seconds,false);
        return [object.x,object.y,spin.angle,spin.z];
    });
}

function pointer() {
    const sprite = { x: 10 };
    const move = gsap.quickTo(sprite, 'x', {duration:0.6, ease:'power3'});
    return Array.from({length:240}, (_, i) => {
        const retarget = i < 80 || (i < 120 && i % 7 === 0) || i === 200;
        const x = (i * 719) % 1601 - 200;
        if (retarget) move(x);
        gsap.globalTimeline.totalTime((i + 1) / 60);
        return [Number(retarget), x, sprite.x];
    });
}

function particles() {
    const object = new pixi.Container();
    object.position.set(1, 10);
    const particle = gsap.to(object, {
        paused:true, duration:2, repeat:-1, ease:'power1.out',
        physics2D:{velocity:150,angle:45,gravity:100}, pixi:{scaleX:0.1,scaleY:0.2}, alpha:0,
    });
    const gun = {angle: 12};
    const bullet = {x:80, y:55};
    const volley = gsap.timeline({paused:true});
    volley.to(gun, {angle:-18, duration:1.3, ease:'power1.inOut'});
    volley.to(bullet, {duration:5.3,physics2D:{
        velocity:712.5,angle:()=>270 + gsap.getProperty(gun,'angle'),gravity:600,
    }},0.8);
    return Array.from({length:400}, (_, i) => {
        const time = (i + 1) / 60;
        particle.totalTime(Math.round(time * 1e7) / 1e7);
        volley.totalTime(time);
        return [object.x,object.y,object.scale.x,object.scale.y,object.alpha,gun.angle,bullet.x,bullet.y];
    });
}

function flings() {
    // Include tiny movements, both sides of the slow-motion threshold and
    // re-entry before the previous movement has ended.
    const cases = [
        [0,0,0,0], [0,0,0,30], [0,0,-45,30], [0,0,60,-90], [0,0,600,1800],
        [-5,0,30,0], [1,0,-14,90], [-1,2,30,45], [0.75,-4,255,-67], [4,5,0,0],
        [-2.6048,3.8008,750,-270],
    ];
    const tracks = cases.map(([x,y,vx,vy]) => {
        const sprite = {x,y,angle:0};
        const track = gsap.timeline({paused:true});
        track.timeScale(1.2);
        track.to(sprite, {inertia:{x:{velocity:vx,end:0},y:{velocity:vy,end:0}}});
        track.fromTo(sprite,{angle:0},{duration:0.4,angle:12,yoyo:true,repeat:1,ease:'power1.inOut'},'<');
        return i => {
            track.totalTime((i + 1) / 60 * track.timeScale());
            return [x,y,vx,vy,track.duration(),sprite.x,sprite.y,sprite.angle];
        };
    });
    return Array.from({length:100}, (_,i)=>tracks.flatMap(step=>step(i)));
}

try {
    const trace = { curves, clips, choices, sequence, repeating, pointer, particles, flings }[process.argv[3]]();
    process.stdout.write(JSON.stringify(trace));
} finally { gsap.ticker.sleep(); }
