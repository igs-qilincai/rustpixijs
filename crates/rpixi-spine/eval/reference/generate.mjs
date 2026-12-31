// Records reference poses and draw data from the official TypeScript runtime.
//
//   node generate.mjs <spine-core package dir> <spine-runtimes/examples dir> <output dir>
//
// The output is derived from Esoteric Software's example exports and must not be committed.
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import * as synthetic from "./synthetic.mjs";

const [coreDir, examplesDir, outDir] = process.argv.slice(2);
if (!outDir) {
	console.error("usage: node generate.mjs <spine-core dir> <examples dir> <output dir>");
	process.exit(2);
}
const manifest = JSON.parse(fs.readFileSync(path.join(coreDir, "package.json"), "utf8"));
const spine = await import(pathToFileURL(path.join(coreDir, manifest.main)).href);

// Exact in f32 and f64, and its multiples stay clear of the 1/30 s key grid and the 1/60 s physics step.
// Otherwise the f64 reference and an f32 runtime may legitimately disagree on which side of a boundary they are.
const DT = Number(process.env.SPINE_EVAL_DT ?? 65 / 4096);
const NONE = 0xffffffff;

class PageTexture extends spine.Texture {
	setFilters () { }
	setWraps () { }
	dispose () { }
}

const strings = [], stringIds = new Map();
const str = s => {
	if (s == null) return NONE;
	if (!stringIds.has(s)) stringIds.set(s, strings.push(s) - 1);
	return stringIds.get(s);
};

class Writer {
	chunks = [];
	size = 0;
	words = new DataView(new ArrayBuffer(1 << 20));
	at = 0;
	reserve () {
		if (this.at + 4 > this.words.byteLength) {
			this.chunks.push(Buffer.from(this.words.buffer.slice(0, this.at)));
			this.at = 0;
		}
		this.size += 4;
	}
	u (v) { this.reserve(); this.words.setUint32(this.at, v, true); this.at += 4; }
	f (v) { this.reserve(); this.words.setFloat32(this.at, v, true); this.at += 4; }
	finish () { this.chunks.push(Buffer.from(this.words.buffer.slice(0, this.at))); return Buffer.concat(this.chunks); }
}
const out = new Writer();

function loadAtlas (text) {
	const atlas = new spine.TextureAtlas(text);
	atlas.pages.forEach((page, index) => page.setTexture(new PageTexture({ index })));
	return atlas;
}

function loadData (atlasText, bytes, binary) {
	const loader = new spine.AtlasAttachmentLoader(loadAtlas(atlasText));
	return binary
		? new spine.SkeletonBinary(loader).readSkeletonData(new Uint8Array(bytes))
		: new spine.SkeletonJson(loader).readSkeletonData(bytes.toString("utf8"));
}

const clipper = new spine.SkeletonClipping();
const core = new spine.SkeletonRendererCore();
let owners = [], invisible = 0;
{
	// The core renderer reports no slot for a command. It ends clipping for a slot right after pushing that
	// slot's command, so watching clipEnd recovers the pairing without copying the render loop.
	const clipEnd = core.clipping.clipEnd.bind(core.clipping);
	core.clipping.clipEnd = slot => {
		if (slot && core.renderCommands.length > owners.length) owners.push(slot);
		return clipEnd(slot);
	};
}

function writeFrame (step, skeleton) {
	out.u(step);
	out.u(skeleton.bones.length);
	for (const bone of skeleton.bones) {
		const p = bone.appliedPose;
		out.u(bone.active ? 1 : 0);
		for (const v of [p.a, p.b, p.c, p.d, p.worldX, p.worldY]) out.f(v);
	}
	out.u(skeleton.slots.length);
	for (const slot of skeleton.drawOrder.appliedPose) out.u(slot.data.index);
	for (const slot of skeleton.slots) {
		const pose = slot.appliedPose, c = pose.color, d = pose.darkColor;
		out.u(str(pose.attachment?.name));
		out.u(pose.sequenceIndex >>> 0);
		for (const v of [c.r, c.g, c.b, c.a]) out.f(v);
		out.u(d ? 1 : 0);
		for (const v of d ? [d.r, d.g, d.b] : [0, 0, 0]) out.f(v);
	}

	owners = [];
	core.render(skeleton);
	const parts = core.renderCommands.map((cmd, i) => [cmd, owners[i]]).filter(([cmd]) => cmd.numVertices > 0 && cmd.numIndices > 0);
	out.u(parts.length);
	for (const [cmd, slot] of parts) {
		const pose = slot.appliedPose, a = pose.attachment.color, s = pose.color, k = skeleton.color, d = pose.darkColor;
		out.u(slot.data.index);
		out.u(cmd.texture.getImage().index);
		out.u(cmd.blendMode);
		for (const v of [k.r * s.r * a.r, k.g * s.g * a.g, k.b * s.b * a.b, k.a * s.a * a.a]) out.f(v);
		out.u(d ? 1 : 0);
		for (const v of d ? [d.r, d.g, d.b] : [0, 0, 0]) out.f(v);
		out.u(cmd.numVertices);
		for (const v of cmd.positions) out.f(v);
		for (const v of cmd.uvs) out.f(v);
		out.u(cmd.numIndices);
		for (const v of cmd.indices) out.u(v);
	}

	// The box around what is drawn. The official getBoundsRect also counts slots that are fully transparent, see how
	// often that matters in the output of this script.
	const edges = [Infinity, Infinity, -Infinity, -Infinity];
	for (const [cmd] of parts)
		for (let i = 0; i < cmd.numVertices * 2; i += 2) {
			const x = cmd.positions[i], y = cmd.positions[i + 1];
			edges[0] = Math.min(edges[0], x);
			edges[1] = Math.min(edges[1], y);
			edges[2] = Math.max(edges[2], x);
			edges[3] = Math.max(edges[3], y);
		}
	const drawn = [edges[0], edges[1], edges[2] - edges[0], edges[3] - edges[1]];
	for (const v of parts.length ? drawn : [NaN, NaN, NaN, NaN]) out.f(v);
	const rect = skeleton.getBoundsRect(clipper);
	if (parts.length && [rect.x, rect.y, rect.width, rect.height].some((v, i) => Math.abs(v - drawn[i]) > 0.05)) invisible++;

	const boxes = new spine.SkeletonBounds();
	boxes.update(skeleton, true);
	out.u(boxes.boundingBoxes.length);
	boxes.polygons.slice(0, boxes.boundingBoxes.length).forEach(polygon => {
		out.u(polygon.length);
		for (const v of polygon) out.f(v);
	});
}

const scenarios = [];

// ops: {step, op: "set" | "add" | "empty", track, name, loop, delay, mix, alpha, additive, eventThreshold}
function record (rig, scenario) {
	const s = { skins: [], yDown: false, defaultMix: 0, move: [0, 0], gravity: null, wind: null, ...scenario };
	spine.Skeleton.yDown = s.yDown;
	const skeleton = new spine.Skeleton(rig.data);
	if (s.skins.length === 1) skeleton.setSkin(s.skins[0]);
	else if (s.skins.length > 1) {
		const skin = new spine.Skin("combined");
		for (const name of s.skins) skin.addSkin(rig.data.findSkin(name));
		skeleton.setSkin(skin);
	}
	skeleton.setupPoseSlots();
	if (s.gravity) [skeleton.gravityX, skeleton.gravityY] = s.gravity;
	if (s.wind) [skeleton.windX, skeleton.windY] = s.wind;
	const stateData = new spine.AnimationStateData(rig.data);
	stateData.defaultMix = s.defaultMix;
	const state = new spine.AnimationState(stateData);
	const events = [];
	let step = 0;
	const log = kind => (entry, event) => events.push({
		step, kind, track: entry.trackIndex, animation: entry.animation.name,
		...(event && {
			name: event.data.name, time: event.time, int: event.intValue, float: event.floatValue, string: event.stringValue ?? "",
			volume: event.volume, balance: event.balance,
		}),
	});
	state.addListener(Object.fromEntries(["start", "interrupt", "end", "dispose", "complete", "event"].map(k => [k, log(k)])));

	const offset = out.size;
	const last = Math.max(...s.samples);
	for (; step <= last; step++) {
		for (const op of s.ops.filter(op => op.step === step)) {
			let entry;
			if (op.op === "set") entry = state.setAnimation(op.track, op.name, op.loop);
			else if (op.op === "add") entry = state.addAnimation(op.track, op.name, op.loop, op.delay ?? 0);
			else entry = state.setEmptyAnimation(op.track, op.mix ?? 0);
			if (op.alpha != null) entry.alpha = op.alpha;
			if (op.additive) entry.additive = true;
			if (op.eventThreshold != null) entry.eventThreshold = op.eventThreshold;
		}
		const dt = step === 0 ? 0 : DT;
		state.update(dt);
		skeleton.update(dt);
		state.apply(skeleton);
		skeleton.x += s.move[0];
		skeleton.y += s.move[1];
		skeleton.updateWorldTransform(spine.Physics.update);
		if (s.samples.includes(step)) writeFrame(step, skeleton);
	}
	spine.Skeleton.yDown = false;
	scenarios.push({ ...s, rig: rig.id, format: rig.format, offset, events, frames: s.samples.length });
}

function scenariosFor (rig) {
	const { data } = rig;
	const names = data.animations.map(a => a.name);
	const named = data.skins.map(s => s.name).filter(n => n !== "default");
	const base = named.includes("full-skins/girl") ? ["full-skins/girl"] : named.slice(0, 1);
	const set = (step, name, extra = {}) => ({ step, op: "set", track: 0, name, loop: true, ...extra });

	for (const name of names)
		record(rig, { group: "animation", label: name, skins: base, ops: [set(0, name)], samples: [0, 13, 37, 96, 150] });
	if (rig.format === "json" && !rig.synthetic) return;

	for (const name of names)
		record(rig, { group: "y-down", label: name, skins: base, yDown: true, ops: [set(0, name)], samples: [0, 37, 96] });

	for (let i = 0; i + 1 < Math.min(names.length, 9); i++) {
		const [a, b, c] = [names[i], names[i + 1], names[(i + 2) % names.length]];
		const label = `${a} > ${b}`;
		record(rig, {
			group: "mix", label, skins: base, defaultMix: 0.25, samples: [30, 34, 40, 47, 60],
			ops: [set(0, a), set(32, b), { step: 38, op: "set", track: 0, name: c, loop: false }],
		});
		record(rig, {
			group: "layer", label, skins: base, samples: [10, 40, 70],
			ops: [set(0, a), set(4, b, { track: 1, alpha: 0.5 }), set(8, c, { track: 2, alpha: 0.7, additive: true })],
		});
		record(rig, {
			group: "queue", label, skins: base, defaultMix: 0.125, samples: [20, 60, 90, 130],
			ops: [
				{ step: 0, op: "set", track: 0, name: a, loop: false, eventThreshold: 1 },
				{ step: 0, op: "add", track: 0, name: b, loop: true, delay: 0.5 },
				set(10, c, { track: 1 }), { step: 70, op: "empty", track: 1, mix: 0.25 },
			],
		});
	}

	if (named.length > 1)
		for (const skin of named)
			record(rig, { group: "skin", label: skin, skins: [skin], ops: [set(0, names[0])], samples: [0, 20] });
	if (named.includes("skin-base"))
		record(rig, {
			group: "skin-combination", label: "outfit", ops: [set(0, "walk")], samples: [0, 20, 90],
			skins: ["skin-base", "nose/short", "eyelids/girly", "eyes/violet", "hair/brown", "clothes/hoodie-orange", "legs/pants-jeans", "accessories/bag", "accessories/hat-red-yellow"],
		});

	if (data.constraints.some(c => c instanceof spine.PhysicsConstraintData))
		for (const yDown of [false, true])
			record(rig, {
				group: yDown ? "physics-y-down" : "physics", label: names[0], skins: base, yDown, move: [1.5, 0.75], gravity: [0.25, 1], wind: [1, 0.5],
				ops: [set(0, names[0])], samples: [5, 30, 60, 120, 200],
			});
}

const rigs = [];
function addRig (id, atlasPath, atlasText, bytes, format, isSynthetic = false) {
	const data = loadData(atlasText, bytes, format === "skel");
	const rig = { id, atlas: atlasPath, format, synthetic: isSynthetic, data };
	const size = Math.hypot(data.width || 100, data.height || 100);
	const clipping = data.skins.some(skin => skin.getAttachments().some(entry => entry.attachment instanceof spine.ClippingAttachment));
	rigs.push({ id, atlas: atlasPath, format, synthetic: isSynthetic, clipping, size, version: data.version });
	scenariosFor(rig);
}

for (const example of fs.readdirSync(examplesDir).sort()) {
	const dir = path.join(examplesDir, example, "export");
	if (!fs.existsSync(dir)) continue;
	const files = fs.readdirSync(dir);
	const atlasFile = files.find(f => f.endsWith(".atlas") && !f.includes("-pma") && !f.includes("-run"));
	if (!atlasFile) {
		console.warn(`skipped ${example}: no atlas`);
		continue;
	}
	const atlasText = fs.readFileSync(path.join(dir, atlasFile), "utf8");
	for (const file of files.filter(f => /\.(skel|json)$/.test(f)).sort())
		addRig(`${example}/export/${file}`, `${example}/export/${atlasFile}`, atlasText, fs.readFileSync(path.join(dir, file)), file.split(".").pop());
}

fs.mkdirSync(path.join(outDir, "synthetic"), { recursive: true });
fs.writeFileSync(path.join(outDir, "synthetic", "synthetic.atlas"), synthetic.atlas);
for (const [name, rig] of Object.entries(synthetic.rigs)) {
	const text = JSON.stringify(rig, null, "\t");
	fs.writeFileSync(path.join(outDir, "synthetic", `${name}.json`), text);
	addRig(`synthetic/${name}.json`, "synthetic/synthetic.atlas", synthetic.atlas, Buffer.from(text), "json", true);
}

// The same scenarios in a form cross_check.cpp can read without a JSON parser.
const plan = [];
for (const s of scenarios) {
	const atlas = rigs.find(rig => rig.id === s.rig).atlas;
	plan.push(["scenario", s.rig, atlas, +s.yDown, s.defaultMix, ...s.move, DT]);
	if (s.gravity) plan.push(["gravity", ...s.gravity]);
	if (s.wind) plan.push(["wind", ...s.wind]);
	for (const skin of s.skins) plan.push(["skin", skin]);
	for (const op of s.ops)
		plan.push(["op", op.step, op.op, op.track, +!!op.loop, op.delay ?? 0, op.mix ?? 0, op.alpha ?? 1, +!!op.additive, op.eventThreshold ?? 0, op.name ?? ""]);
	for (const sample of s.samples) plan.push(["sample", sample]);
	plan.push(["run"]);
}
fs.writeFileSync(path.join(outDir, "plan.txt"), plan.map(fields => fields.join("\t") + "\n").join(""));

fs.writeFileSync(path.join(outDir, "frames.bin"), out.finish());
fs.writeFileSync(path.join(outDir, "scenarios.json"), JSON.stringify({ spineCore: manifest.version, dt: DT, strings, rigs, scenarios }));
const count = scenarios.reduce((n, s) => n + s.frames, 0);
console.log(`spine-core ${manifest.version}: ${rigs.length} rigs, ${scenarios.length} scenarios, ${count} frames, ${(out.size / 1e6).toFixed(1)} MB`);
console.log(`getBoundsRect includes invisible slots in ${invisible} frames`);
