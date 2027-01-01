// Draws skeletons with PixiJS and the official runtime.

import { Assets, Container, Sprite, Texture, autoDetectRenderer } from 'pixi.js';
import {
    ClippingAttachment, MeshAttachment, RegionAttachment, SkeletonClipping, Skin, Spine,
} from '@esotericsoftware/spine-pixi-v8';

import { areaOf, packShots } from './shots.mjs';
import { referenceShot } from './reference.mjs';

const BLENDS = ['normal', 'add', 'multiply', 'screen'];
const surface = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
let renderer;

async function load({ skeleton, atlas }) {
    const [skeletonName, atlasName] = [skeleton, atlas].map((path) => `/examples/${path}`);
    await Assets.load([skeletonName, atlasName]);
    return () => Spine.from({ skeleton: skeletonName, atlas: atlasName, autoUpdate: false });
}

function play(create, { animation, skins }) {
    const spine = create();
    if (skins.length > 0) {
        const skin = new Skin('all');
        for (const name of skins) skin.addSkin(spine.skeleton.data.findSkin(name));
        spine.skeleton.setSkin(skin);
        spine.skeleton.setupPoseSlots();
    }
    spine.state.setAnimation(0, animation, true);
    return spine;
}

/** Calls `visit` at every shot. */
function advance(spine, { shots }, step, visit) {
    for (let number = 0; number <= shots.at(-1); number++) {
        spine.update(number === 0 ? 0 : step);
        if (shots.includes(number)) visit(number);
    }
}

/** Puts squares into slots. */
function addObjects(spine, { objects }) {
    for (const { slot, size, color, follow, tint } of objects) {
        const square = new Sprite({ texture: Texture.WHITE, anchor: 0.5, width: size, height: size, tint: `rgb(${color})` });
        // Its transform becomes that of the slot.
        const holder = new Container();
        holder.addChild(square);
        spine.addSlotObject(slot, holder, { followAttachmentTimeline: follow, followSlotColor: tint });
    }
}

/** What there is to play, without drawing it. */
globalThis.describe = async (files) => {
    const spine = (await load(files))();
    const { skeleton } = spine;
    const description = {
        slots: skeleton.slots.length,
        animations: skeleton.data.animations.map(({ name, duration }) => ({ name, duration })),
        skins: skeleton.data.skins.map(({ name }) => name),
    };
    spine.destroy();
    return description;
};

/** The box around the shots of each run, plus slots where a node would be clipped. */
globalThis.measure = async ({ step, runs, ...files }) => {
    const create = await load(files);
    const clipping = new SkeletonClipping();
    return runs.map((run) => {
        const box = [Infinity, Infinity, -Infinity, -Infinity];
        const clipped = new Set();
        const spine = play(create, run);
        advance(spine, run, step, () => {
            // The first active slot after each outline is enough. It can change with the draw order.
            let outline;
            for (const slot of spine.skeleton.drawOrder.appliedPose) {
                if (outline && slot.bone.active) clipped.add(slot.data.index);
                if (outline && (slot.bone.active || outline.endSlot === slot.data)) outline = undefined;
                const attachment = slot.appliedPose.attachment;
                if (slot.bone.active && attachment instanceof ClippingAttachment) outline = attachment;
            }
            const { x, y, width, height } = spine.skeleton.getBoundsRect(clipping);
            if (!Number.isFinite(width)) return;
            box.splice(0, 2, Math.min(box[0], x), Math.min(box[1], y));
            box.splice(2, 2, Math.max(box[2], x + width), Math.max(box[3], y + height));
        });
        spine.destroy();
        return { box: Number.isFinite(box[0]) ? box : [0, 0, 1, 1], clipped: [...clipped] };
    });
};

/** Draws all shots and uploads them, run by run. */
globalThis.draw = async ({ step, size, background, runs, ...files }, upload) => {
    const preference = new URLSearchParams(location.search).get('backend');
    renderer ??= await autoDetectRenderer({
        preference, width: size, height: size, background: `rgb(${background})`, antialias: false, resolution: 1,
    });
    if (renderer.name !== preference) throw new Error(`it draws with ${renderer.name} instead of ${preference}`);
    const create = await load(files);
    const pages = Assets.get(`/examples/${files.atlas}`).pages.map((page) => page.texture.texture);
    for (const [index, run] of runs.entries()) {
        const stage = new Container();
        const spine = play(create, run);
        const [scale, x, y] = run.transform;
        spine.scale.set(scale);
        spine.position.set(x, y);
        addObjects(spine, run);
        stage.addChild(spine);
        const shots = [];
        advance(spine, run, step, (number) => {
            const draw = () => renderer.render(stage);
            const capture = () => ({ width: size, height: size, pixels: readPixels(size), ...geometryOf(spine, pages) });
            shots.push(referenceShot(spine, run.objects, number, draw, capture));
        });
        const { ok, status } = await fetch(`${upload}/${index}`, { method: 'POST', body: packShots(shots) });
        if (!ok) throw new Error(`the upload failed with status ${status}`);
        stage.destroy({ children: true });
    }
};

/** Has to be called in the task that has drawn the canvas. */
function readPixels(size) {
    Object.assign(surface.canvas, { width: size, height: size });
    surface.drawImage(renderer.canvas, 0, 0);
    return surface.getImageData(0, 0, size, size).data;
}

/** What the render pipe has just given to the batcher, see SpinePipe.ts. */
function geometryOf(spine, pages) {
    const bones = spine.skeleton.bones.map((bone) => {
        if (!bone.active) return null;
        const { a, b, c, d, worldX, worldY } = bone.appliedPose;
        // As in Spine.bone_transform, map y-down slot objects to y-down skeleton space.
        return [a, c, -b, -d, worldX, worldY];
    });
    const order = spine.skeleton.drawOrder.appliedPose.map((slot) => slot.data.index);
    const attachments = spine.skeleton.slots.map((slot) => slot.appliedPose.attachment?.name ?? null);
    const slots = [];
    const points = [];
    for (const slot of spine.skeleton.drawOrder.appliedPose) {
        const { attachment } = slot.appliedPose;
        if (!slot.bone.active) continue;
        if (!(attachment instanceof RegionAttachment || attachment instanceof MeshAttachment)) continue;
        const data = spine._getCachedData(slot, attachment);
        if (data.skipRender) continue;
        const { vertices, uvs } = data.clipped ? data.clippedData : data;
        const count = data.clipped ? data.clippedData.vertexCount : vertices.length / 2;
        const indices = data.clipped ? data.clippedData.indices.subarray(0, data.clippedData.indicesCount) : data.indices;
        const own = [];
        for (let i = 0; i < count * 2; i += 2) own.push(vertices[i], vertices[i + 1], uvs[i], uvs[i + 1]);
        points.push(...own);
        const { r, g, b, a } = data.color;
        slots.push({
            slot: slot.data.index,
            page: pages.indexOf(data.texture),
            blend: BLENDS[slot.data.blendMode],
            color: [r, g, b, a],
            dark: slot.appliedPose.darkColor ? [data.darkColor.r, data.darkColor.g, data.darkColor.b] : null,
            vertices: count,
            indices: indices.length,
            clipped: Boolean(data.clipped),
            region: attachment instanceof RegionAttachment,
            triangles: Array.from(indices),
            area: areaOf(own, indices),
        });
    }
    return { bones, order, attachments, slots, points: Float32Array.from(points) };
}

Assets.setPreferences({ preferWorkers: false });
globalThis.isReady = true;
