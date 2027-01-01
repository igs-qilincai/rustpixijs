#!/usr/bin/env node
// Measures how long a movement of the pointer takes with 10,000 interactive nodes: in PixiJS 8.24.0 and rpixi, both in
// Chrome, and in rpixi on the desktop.
//
//     node crates/rpixi/tests/measure-events.mjs
//
// The scenes are those of app/events/speed.rs. In Chrome, the time contains making and dispatching the DOM event, which
// "nothing" shows alone. Nothing is drawn meanwhile. Stop everything else that keeps the computer busy.

import { spawnSync } from 'node:child_process';
import { existsSync } from 'node:fs';
import { readFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';

import { Chrome } from '../../../tests/visual/driver/chrome.mjs';
import { serve } from '../../../tests/visual/driver/server.mjs';
import { ROOT, UPSTREAM } from '../../../tests/visual/driver/tools.mjs';

const PIXI = resolve(UPSTREAM, '../npm/pixi.js/dist');
const SETUPS = ['Flat', 'Grouped', 'Hover', 'Global'];
const [MOVES, WARMUP, ROUNDS] = [1000, 2, 11];

/** Runs in the page. */
async function build(setup) {
    const PIXI = await import('/pixi/pixi.min.mjs');
    PIXI.Ticker.system.autoStart = false;
    PIXI.Ticker.system.stop();
    const canvas = document.createElement('canvas');
    canvas.style.cssText = 'position: fixed; left: 0; top: 0';
    document.body.append(canvas);
    const scene = { canvas, calls: 0 };
    if (setup === 'nothing') {
        canvas.addEventListener('pointermove', () => scene.calls++);
        return scene;
    }
    const renderer = await PIXI.autoDetectRenderer({ canvas, width: 800, height: 600, preference: 'webgl' });
    const count = () => scene.calls++;
    const stage = new PIXI.Container({ eventMode: 'static' });
    stage.on('pointermove', count);
    for (let row = 0; row < 80; row++) {
        const parent = setup === 'Flat' ? stage : stage.addChild(new PIXI.Container());
        for (let column = 0; column < 125; column++) {
            const node = new PIXI.Sprite({ texture: PIXI.Texture.WHITE, eventMode: 'static' });
            node.position.set(column * 6, row * 7);
            node.setSize(5, 6);
            parent.addChild(node);
            if (setup === 'Hover') node.on('pointerover', count).on('pointerout', count);
            if (setup === 'Global') node.on('globalpointermove', count);
        }
    }
    renderer.render(stage);
    return scene;
}

async function measurePixi() {
    const moves = await readFile(join(import.meta.dirname, 'speed/moves.js'), 'utf8');
    const run = moves.slice(moves.indexOf('(canvas')).replace(/;\s*$/, '');
    const server = await serve({ '/pixi/': PIXI, '/': join(ROOT, 'tests/visual/driver') }, '/.');
    const chrome = await Chrome.launch();
    try {
        const results = new Map();
        for (const setup of ['nothing', ...SETUPS]) {
            const page = await chrome.newPage();
            await page.open(`${server.url}/page.html`);
            const code = `(async () => {
                const scene = await (${build})('${setup}');
                const time = (${run})(scene.canvas, ${MOVES}, ${WARMUP}, ${ROUNDS});
                return { time, calls: scene.calls / ${WARMUP + ROUNDS} };
            })()`;
            results.set(setup, await page.evaluate(code));
            if (page.errors.length > 0) throw new Error(page.errors.join('\n'));
        }
        return results;
    } finally {
        await chrome.close();
        await server.close();
    }
}

function measureRpixi(command, args) {
    const options = { cwd: ROOT, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] };
    const { status, stdout } = spawnSync(command, args, options);
    const results = new Map();
    for (const [, setup, time, calls] of stdout.matchAll(/speed: (\w+) ([\d.]+) (\d+)/g)) {
        results.set(setup, { time: Number(time), calls: Number(calls) });
    }
    if (status !== 0 || results.size !== SETUPS.length) throw new Error(`no results:\n${stdout}`);
    return results;
}

if (!existsSync(PIXI)) throw new Error('PixiJS is missing; run scripts/fetch-reference.sh');
const test = ['-p', 'rpixi', '--test', 'app', '--release'];
const only = ['--', '--include-ignored', '--nocapture', 'speed_of_movements'];
const columns = {
    'PixiJS, Chrome': await measurePixi(),
    'rpixi, Chrome': measureRpixi('node', ['tests/visual/run.mjs', 'test', ...test, ...only]),
    'rpixi, desktop': measureRpixi('cargo', ['test', ...test, ...only]),
};
const rows = {};
for (const setup of ['nothing', ...SETUPS]) {
    const results = Object.entries(columns).filter(([, results]) => results.has(setup));
    const calls = new Set(results.map(([, results]) => results.get(setup).calls));
    if (calls.size > 1) throw new Error(`${setup}: different numbers of calls: ${[...calls].join(', ')}`);
    const times = results.map(([name, results]) => [name, Number(results.get(setup).time.toFixed(2))]);
    rows[setup] = { ...Object.fromEntries(times), 'calls per round': [...calls][0] };
}
console.log('Microseconds per movement, median of 11 rounds with 1000 movements each:');
console.table(rows);
