#!/usr/bin/env node
// Lets PixiJS 8.24.0 write down which events a scene gets for the input in fixtures/events.json. The tests in
// app/events/conformance.rs compare rpixi with that. Run this again after a change of the scene or the input:
//
//     node crates/rpixi/tests/record-events.mjs [--check]
//
// With --check, nothing is written, and the exit code says whether the file is up to date. PixiJS and Chrome are found as
// tests/demos/README.md says.

import { existsSync } from 'node:fs';
import { readFile, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';

import { Chrome } from '../../../tests/visual/driver/chrome.mjs';
import { sendInput } from '../../../tests/visual/driver/input.mjs';
import { serve } from '../../../tests/visual/driver/server.mjs';
import { ROOT, UPSTREAM } from '../../../tests/visual/driver/tools.mjs';

const FILE = join(import.meta.dirname, 'fixtures/events.json');
const PIXI = resolve(UPSTREAM, '../npm/pixi.js/dist');
const LEFT = 40;
const TOP = 30;

/** Runs in the page. */
async function start({ nodes, size, kinds, left, top }) {
    // Clicks are counted by this clock.
    let time = 0;
    performance.now = () => time;
    const PIXI = await import('/pixi/pixi.min.mjs');
    // It would repeat movements whenever it likes.
    PIXI.Ticker.system.autoStart = false;
    PIXI.Ticker.system.stop();
    const canvas = document.createElement('canvas');
    canvas.style.cssText = `position: fixed; left: ${left}px; top: ${top}px`;
    document.body.append(canvas);
    const [width, height] = size;
    const renderer = await PIXI.autoDetectRenderer({ canvas, width, height, preference: 'webgl' });

    const log = [];
    const round = (value) => Math.round(value * 10) / 10 + 0;
    const all = new Map();
    for (const { name, parent, at = [0, 0], rect, area, mode, cursor, children, global } of nodes) {
        const node = new PIXI.Graphics({ label: name, x: at[0], y: at[1] });
        if (rect) node.rect(...rect).fill('white');
        if (area) node.hitArea = new PIXI.Rectangle(...area);
        if (mode) node.eventMode = mode;
        if (cursor) node.cursor = cursor;
        if (children === false) node.interactiveChildren = false;
        for (const kind of kinds) {
            if (kind.startsWith('global') && !global) continue;
            for (const capture of [false, true]) {
                const listener = (event) => {
                    const { global: place, button, buttons, detail, target, eventPhase } = event;
                    const at = `${round(place.x)},${round(place.y)}`;
                    const head = [kind, target?.label ?? '-', at, button, buttons, detail ?? 0].join(' ');
                    if (log.at(-1)?.head !== head) log.push({ head, calls: [] });
                    log.at(-1).calls.push(`${name}${capture ? '!' : ''}${eventPhase}`);
                };
                node.addEventListener(kind, listener, { capture });
            }
        }
        all.get(parent)?.addChild(node);
        all.set(name, node);
    }
    renderer.render(all.get(nodes[0].name));
    globalThis.recorder = {
        advance: (ms) => (time += ms),
        take: () => ({
            log: log.splice(0).map(({ head, calls }) => `${head}: ${calls.join(' ')}`),
            cursor: canvas.style.cursor,
        }),
    };
}

/** Turns the commands of the file into those of the driver. Commands that only concern the clock give nothing. */
class Hand {
    #mouse = { x: 0, y: 0, buttons: 0, modifiers: 0 };
    #fingers = new Map();

    read(command) {
        const [name, ...args] = command.split(' ');
        const numbers = args.map(Number);
        const mouse = this.#mouse;
        const BUTTONS = { left: 1, right: 2, middle: 4, back: 8, forward: 16 };
        const KEYS = { alt: 1, ctrl: 2, meta: 4, shift: 8 };
        const finger = (kind) => {
            const [id, x, y] = numbers;
            if (kind !== 'touchEnd') this.#fingers.set(id, { id, x: x + LEFT, y: y + TOP });
            const point = this.#fingers.get(id);
            if (kind !== 'touchEnd') return { kind, points: [...this.#fingers.values()] };
            // Chrome lifts the fingers that it is told.
            this.#fingers.delete(id);
            return { kind, points: [point] };
        };
        switch (name) {
            case 'move': {
                mouse.x = numbers[0] + LEFT;
                mouse.y = numbers[1] + TOP;
                const held = Object.keys(BUTTONS).find((button) => mouse.buttons & BUTTONS[button]);
                return { kind: 'mouseMove', ...mouse, button: held ?? 'none' };
            }
            case 'down':
                mouse.buttons |= BUTTONS[args[0]];
                return { kind: 'mouseDown', ...mouse, button: args[0], clickCount: 1 };
            case 'up':
                mouse.buttons &= ~BUTTONS[args[0]];
                return { kind: 'mouseUp', ...mouse, button: args[0], clickCount: 1 };
            case 'wheel':
                return { kind: 'wheel', x: mouse.x, y: mouse.y, modifiers: mouse.modifiers, deltaX: numbers[0], deltaY: numbers[1] };
            case 'keys':
                mouse.modifiers = args.reduce((sum, key) => sum | KEYS[key], 0);
                return null;
            case 'touch':
                return finger('touchStart');
            case 'drag':
                return finger('touchMove');
            case 'lift':
                return finger('touchEnd');
            case 'cancel':
                this.#fingers.clear();
                return { kind: 'touchCancel' };
            case 'wait':
                return null;
            default:
                throw new Error(`unknown command ${command}`);
        }
    }
}

async function record(fixture) {
    const server = await serve({ '/pixi/': PIXI, '/': join(ROOT, 'tests/visual/driver') }, '/.');
    const chrome = await Chrome.launch();
    try {
        const page = await chrome.newPage();
        await page.send('Emulation.setDeviceMetricsOverride', {
            width: 640,
            height: 480,
            deviceScaleFactor: 1,
            mobile: false,
        });
        await page.open(`${server.url}/page.html`);
        const scene = { ...fixture, steps: undefined, left: LEFT, top: TOP };
        await page.evaluate(`(${start})(${JSON.stringify(scene)})`);
        const hand = new Hand();
        const steps = [];
        for (const { input } of fixture.steps) {
            const command = hand.read(input);
            const pause = input.startsWith('wait ') ? Number(input.slice(5)) : 10;
            await page.evaluate(`recorder.advance(${pause})`);
            if (command) await sendInput(page, JSON.stringify(command));
            // Movements arrive with the next frame.
            await page.evaluate('new Promise((done) => requestAnimationFrame(() => setTimeout(done)))');
            steps.push({ input, ...(await page.evaluate('recorder.take()')) });
        }
        if (page.errors.length > 0) throw new Error(page.errors.join('\n'));
        return { ...fixture, steps };
    } finally {
        await chrome.close();
        await server.close();
    }
}

if (!existsSync(PIXI)) throw new Error('PixiJS is missing; run scripts/fetch-reference.sh');
const before = await readFile(FILE, 'utf8');
const after = `${JSON.stringify(await record(JSON.parse(before)), null, 1)}\n`;
if (!process.argv.includes('--check')) {
    await writeFile(FILE, after);
} else if (after !== before) {
    console.error('PixiJS gives other events than those in the file');
    process.exit(1);
}
