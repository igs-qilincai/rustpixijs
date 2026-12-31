// Hand-written rigs for 4.3 features that the official example exports do not use.
// They are test inputs written for this evaluation, not Spine Editor exports.

// Built from lines, because scripts/prepush-check.sh takes the plain text for a Spine export.
export const atlas = [
	"synthetic.png",
	"\tsize: 64, 64",
	"\tfilter: Linear, Linear",
	"quad",
	"\tbounds: 0, 0, 16, 16",
	"quad-rotated",
	"\tbounds: 16, 0, 16, 8",
	"\trotate: 90",
	"trimmed",
	"\tbounds: 32, 0, 8, 8",
	"\toffsets: 2, 3, 16, 16",
	"seq01",
	"\tbounds: 0, 32, 8, 8",
	"seq02",
	"\tbounds: 8, 32, 8, 8",
	"seq03",
	"\tbounds: 16, 32, 8, 8",
	"",
	"synthetic_2.png",
	"\tsize: 32, 32",
	"\tfilter: Nearest, Nearest",
	"\tpma: true",
	"second",
	"\tbounds: 4, 4, 16, 16",
	"",
].join("\n");

const header = { hash: "synthetic", spine: "4.3.00", x: -100, y: -100, width: 200, height: 200 };
const region = (extra = {}) => ({ width: 32, height: 32, ...extra });
const quadMesh = (size, extra = {}) => ({
	type: "mesh",
	uvs: [0, 1, 1, 1, 1, 0, 0, 0],
	triangles: [0, 1, 2, 2, 3, 0],
	vertices: [-size, -size, size, -size, size, size, -size, size],
	hull: 4,
	width: 16,
	height: 16,
	...extra,
});
const inherits = ["normal", "onlyTranslation", "noRotationOrReflection", "noScale", "noScaleOrReflection"];
const spin = (degrees, seconds = 2) => ({ rotate: [{ value: 0 }, { time: seconds, value: degrees }] });

export const rigs = {
	"synthetic-inherit": {
		skeleton: header,
		bones: [
			{ name: "root" },
			{ name: "parent", parent: "root", rotation: 30, scaleX: 1.5, scaleY: 0.5, shearX: 10, x: 20, y: 10 },
			...inherits.map((inherit, i) => ({
				name: inherit, parent: "parent", inherit, x: 10 * i, y: 5 * i, rotation: 15 * i, scaleX: 1.2,
			})),
			{ name: "switching", parent: "parent", x: 40, y: 0 },
		],
		slots: [{ name: "s", bone: "switching", attachment: "quad" }],
		skins: [{ name: "default", attachments: { s: { quad: region() } } }],
		animations: {
			inherit: {
				bones: {
					parent: {
						...spin(270), scale: [{ x: 1, y: 1 }, { time: 1, x: -1.5, y: 0.5 }, { time: 2 }],
						shearx: [{ value: 0 }, { time: 2, value: 25 }], sheary: [{ value: 0 }, { time: 2, value: -25 }],
					},
					switching: {
						inherit: inherits
							.map((inherit, i) => ({ time: i * 0.4, inherit })),
						scalex: [{ value: 1 }, { time: 2, value: 2 }], scaley: [{ value: 1, curve: "stepped" }, { time: 1, value: 0.5 }],
					},
				},
			},
		},
	},

	"synthetic-clip": {
		skeleton: header,
		bones: [{ name: "root" }, { name: "clip", parent: "root" }, { name: "art", parent: "root" }],
		slots: [
			{ name: "clip", bone: "clip", attachment: "concave" },
			{ name: "inside", bone: "art", attachment: "quad", color: "ff8040ff" },
			{ name: "mesh", bone: "art", attachment: "mesh" },
			{ name: "after", bone: "art", attachment: "quad" },
		],
		skins: [{
			name: "default",
			attachments: {
				clip: {
					concave: { type: "clipping", end: "mesh", vertexCount: 5, vertices: [-20, -20, 20, -20, 20, 20, 0, 0, -20, 20] },
					convex: { type: "clipping", end: "mesh", convex: true, vertexCount: 4, vertices: [-20, -20, 20, -20, 24, 20, -20, 24] },
					inverse: { type: "clipping", end: "mesh", inverse: true, vertexCount: 4, vertices: [-10, -10, 10, -10, 10, 10, -10, 10] },
				},
				inside: { quad: region({ width: 40, height: 40 }) },
				mesh: { mesh: quadMesh(22, { path: "quad" }) },
				after: { quad: region({ x: 60 }) },
			},
		}],
		animations: {
			concave: { bones: { clip: spin(180), art: { translate: [{}, { time: 2, x: 15, y: 5 }] } } },
			convex: { slots: { clip: { attachment: [{ name: "convex" }] } }, bones: { clip: spin(90), art: { translate: [{}, { time: 2, x: 15, y: 5 }] } } },
			inverse: { slots: { clip: { attachment: [{ name: "inverse" }] } }, bones: { clip: spin(90), art: { translate: [{}, { time: 2, x: 15, y: 5 }] } } },
		},
	},

	"synthetic-slots": {
		skeleton: header,
		bones: [{ name: "root" }, ...[0, 1, 2, 3, 4].map(i => ({ name: `b${i}`, parent: "root", x: 30 * i, rotation: 10 * i }))],
		slots: [
			{ name: "normal", bone: "b0", attachment: "quad", color: "ff800080" },
			{ name: "additive", bone: "b1", attachment: "quad-rotated", blend: "additive" },
			{ name: "multiply", bone: "b2", attachment: "trimmed", blend: "multiply" },
			{ name: "screen", bone: "b3", attachment: "second", blend: "screen", color: "ffffffff", dark: "204060" },
			{ name: "sequence", bone: "b4", attachment: "seq" },
			{ name: "linked", bone: "b0", attachment: "linked" },
			{ name: "source", bone: "b1", attachment: "source" },
		],
		skins: [
			{
				name: "default",
				attachments: {
					normal: { quad: region({ rotation: 45, scaleX: 2, x: 3, y: 4, color: "80ff80ff" }) },
					additive: { "quad-rotated": region() },
					multiply: { trimmed: region() },
					screen: { second: region() },
					sequence: { seq: region({ path: "seq", sequence: { count: 3, start: 1, digits: 2, setup: 1 } }) },
					source: { source: quadMesh(10, { path: "quad" }) },
				},
			},
			{ name: "variant", attachments: { linked: { linked: { type: "linkedmesh", path: "second", skin: "default", source: "source", slot: "source", width: 16, height: 16, timelines: true } } } },
		],
		events: { plain: { int: 3, float: 1.5, string: "default" }, sound: { audio: "step.wav", volume: 0.5, balance: -0.25 } },
		animations: {
			slots: {
				slots: {
					normal: { rgb: [{ color: "ff0000" }, { time: 1, color: "00ff00" }], alpha: [{ value: 1 }, { time: 1.5, value: 0 }] },
					additive: { rgba: [{ color: "ffffffff", curve: [0.2, 1, 0.6, 0.2, 0.2, 1, 0.6, 0.2, 0.2, 1, 0.6, 0.2, 0.2, 1, 0.6, 0.2] }, { time: 1, color: "20406080" }] },
					screen: { rgb2: [{ light: "ffffff", dark: "000000" }, { time: 1.5, light: "804020", dark: "ff8040" }] },
				},
				attachments: {
					default: {
						sequence: { seq: { sequence: [{ mode: "loop", delay: 0.125 }, { time: 1, mode: "pingpong", index: 1, delay: 0.25 }] } },
						source: { source: { deform: [{}, { time: 1, offset: 2, vertices: [5, -5, 5, 5] }, { time: 2 }] } },
					},
				},
				drawOrder: [{ time: 0.5, offsets: [{ slot: "normal", offset: 3 }] }, { time: 1.5 }],
				events: [
					{ name: "plain" },
					{ time: 0.5, name: "plain", int: 7, float: 2.25, string: "keyed" },
					{ time: 1.25, name: "sound", volume: 0.75, balance: 0.5 },
				],
			},
		},
	},

	"synthetic-draw-order-folder": {
		skeleton: header,
		bones: [{ name: "root" }, { name: "b2", parent: "root" }],
		slots: ["normal", "additive", "multiply", "screen"].map(name => ({ name, bone: "b2", attachment: "quad" })),
		skins: [{ name: "default", attachments: Object.fromEntries(["normal", "additive", "multiply", "screen"].map(s => [s, { quad: region() }])) }],
		animations: {
			folder: {
				drawOrderFolder: [{
					slots: ["additive", "multiply", "screen"],
					keys: [{ time: 0.25, offsets: [{ slot: "additive", offset: 2 }] }, { time: 1, offsets: [{ slot: "multiply", offset: 1 }] }, { time: 1.5 }],
				}],
				bones: { b2: spin(90) },
			},
		},
	},

	"synthetic-constraints": {
		skeleton: { ...header, referenceScale: 80 },
		bones: [
			{ name: "root" },
			{ name: "driver", parent: "root", x: 10, y: 20 },
			{ name: "driven", parent: "root", x: -40, rotation: 5 },
			{ name: "slid", parent: "root", x: 60 },
			{ name: "pathroot", parent: "root", y: 50 },
			{ name: "p1", parent: "pathroot", length: 20 },
			{ name: "p2", parent: "p1", x: 20, length: 20 },
			{ name: "p3", parent: "p2", x: 20, length: 20 },
			{ name: "arm", parent: "root", y: -40, length: 30 },
			{ name: "forearm", parent: "arm", x: 30, length: 25 },
			{ name: "target", parent: "root", x: 30, y: -10 },
			{ name: "swing", parent: "driver", x: 5, length: 40, rotation: -90 },
			{ name: "stretchy", parent: "swing", x: 40, length: 20 },
		],
		slots: [
			{ name: "path", bone: "root", attachment: "path" },
			{ name: "s1", bone: "p3", attachment: "quad" },
			{ name: "s2", bone: "forearm", attachment: "quad" },
			{ name: "s3", bone: "stretchy", attachment: "quad" },
			{ name: "box", bone: "driven", attachment: "box" },
		],
		constraints: [
			{ type: "ik", name: "ik", bones: ["arm", "forearm"], target: "target", softness: 5, stretch: true, compress: true, bendPositive: false },
			{
				type: "transform", name: "transform", bones: ["driven"], source: "driver", clamp: true, mixRotate: 0.8, mixX: 0.5, mixY: 0.6, mixScaleX: 0.7,
				properties: {
					rotate: { offset: 5, to: { x: { max: 60, scale: 0.4 }, scaleX: { offset: 1, max: 2, scale: 0.01 } } },
					y: { to: { rotate: { max: 90, scale: 1.5 }, y: { max: 50, scale: 0.5 } } },
				},
			},
			{ type: "path", name: "path", bones: ["p1", "p2", "p3"], slot: "path", rotateMode: "chainScale", spacingMode: "percent", spacing: 0.2, position: 0.1, rotation: 5 },
			{ type: "slider", name: "slider", animation: "slider-pose", bone: "driver", property: "x", from: 0, to: 0, scale: 0.02, max: 1, additive: true, mix: 0.8 },
			{ type: "slider", name: "timed", animation: "slider-loop", loop: true, time: 0.25 },
			{ type: "physics", name: "swing", bone: "swing", rotate: 0.9, x: 0.5, y: 0.5, inertia: 0.6, strength: 60, damping: 0.9, mass: 2, wind: 1, gravity: 3 },
			{ type: "physics", name: "stretchy", bone: "stretchy", scaleX: 0.7, shearX: 0.4, scaleY: "volume", inertia: 0.5, strength: 90, damping: 0.8, gravity: 5, fps: 45 },
		],
		skins: [{
			name: "default",
			attachments: {
				path: { path: { type: "path", vertexCount: 6, lengths: [60, 120], vertices: [-60, 40, -40, 60, -20, 90, 20, 90, 40, 60, 70, 40], constantSpeed: true } },
				s1: { quad: region() }, s2: { quad: region() }, s3: { quad: region() },
				box: { box: { type: "boundingbox", vertexCount: 4, vertices: [-20, -10, 20, -10, 20, 10, -20, 10] } },
			},
		}],
		animations: {
			drive: {
				bones: {
					driver: { ...spin(120), translate: [{}, { time: 0.75, x: 45, y: 25, curve: [1, 45, 1.2, 10, 1, 25, 1.2, 60] }, { time: 2 }] },
					target: { translate: [{}, { time: 1, x: -50, y: 30 }, { time: 2 }] },
				},
				ik: { ik: [{ mix: 1, softness: 5, bendPositive: false, stretch: true }, { time: 1, mix: 0.4, softness: 20, bendPositive: true }, { time: 2, mix: 1, bendPositive: false }] },
				transform: { transform: [{ mixRotate: 0.8, mixX: 0.5, mixY: 0.6, mixScaleX: 0.7 }, { time: 2, mixRotate: 0.1, mixX: 1, mixY: 0, mixScaleX: 0 }] },
				path: { path: { position: [{ value: 0 }, { time: 2, value: 0.5 }], spacing: [{ value: 0.2 }, { time: 2, value: 0.1 }], mix: [{ mixRotate: 1 }, { time: 2, mixRotate: 0.2, mixX: 0.5, mixY: 1 }] } },
				slider: { timed: { time: [{ value: 0 }, { time: 2, value: 3 }], mix: [{ value: 1 }, { time: 2, value: 0.25 }] } },
				physics: { swing: { gravity: [{ value: 3 }, { time: 1, value: -2 }], reset: [{ time: 1.5 }] }, "": { wind: [{ value: 0 }, { time: 1, value: 2 }] } },
			},
			"slider-pose": { bones: { slid: { rotate: [{ value: 0 }, { time: 1, value: 90 }], translate: [{}, { time: 1, y: 40 }] } } },
			"slider-loop": { bones: { slid: { scale: [{}, { time: 0.5, x: 2, y: 0.5 }, { time: 1 }] } } },
		},
	},
};
