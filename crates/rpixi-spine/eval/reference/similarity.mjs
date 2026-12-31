// Estimates how closely the solvers of the candidates follow the official spine-cpp source: how many of the C++ local
// variables they also declare, and how much of the C++ token sequence they contain in the same order.
//
//     node similarity.mjs <spine-cpp dir> <spine2d crate dir> <spine_runtime crate dir> <chine crate dir>

import fs from "node:fs";
import path from "node:path";

const [cppDir, ...crateDirs] = process.argv.slice(2);
if (crateDirs.length !== 3) {
	console.error("usage: node similarity.mjs <spine-cpp dir> <spine2d dir> <spine_runtime dir> <chine dir>");
	process.exit(2);
}
const crates = ["spine2d", "spine_runtime", "chine"];

// [spine-cpp, spine2d, spine_runtime, chine], each as [file, start of the function]
const functions = {
	"physics update": [
		["src/spine/PhysicsConstraint.cpp", "void PhysicsConstraint::update("],
		["src/runtime/skeleton/physics.rs", "pub(super) fn apply("],
		["src/skeleton/physics.rs", "pub(crate) fn update_physics("],
		["src/constraint/physics.rs", "pub(crate) fn solve("],
	],
	"two-bone IK": [
		["src/spine/IkConstraint.cpp", "void IkConstraint::apply(Skeleton &skeleton, BonePose &parent"],
		["src/runtime/skeleton/ik.rs", "fn apply_two("],
		["src/skeleton/ik.rs", "pub(crate) fn apply2("],
		["src/constraint/ik.rs", "fn apply2("],
	],
	"path positions": [
		["src/spine/PathConstraint.cpp", "Array<float> &PathConstraint::computeWorldPositions("],
		["src/runtime/skeleton/path.rs", "fn compute_path_world_positions("],
		["src/skeleton/path.rs", "fn compute_path_positions("],
		["src/constraint/path.rs", "fn compute_world_positions("],
	],
};

const KEYWORDS = new Set(("float int size_t bool const void if else for while do switch case break return default true " +
	"false new auto let mut fn pub super crate in match as usize f32 i32 u32 self Self some none Some None matches ref " +
	"loop struct impl use MathUtil Array").split(" "));

function functionBody (dir, [file, start]) {
	const text = fs.readFileSync(path.join(dir, file), "utf8");
	const from = text.indexOf(start);
	if (from < 0) throw new Error("no " + start + " in " + file);
	for (let i = text.indexOf("{", from + start.length), depth = 0; i < text.length; i++) {
		if (text[i] === "{") depth++;
		else if (text[i] === "}" && --depth === 0)
			return text.slice(from, i + 1).replace(/\/\*[\s\S]*?\*\//g, "").replace(/\/\/.*$/gm, "");
	}
	throw new Error("unbalanced " + start);
}

// snake_case, camelCase, _member and getMember all become member.
const plain = name => name.replace(/^_/, "").replace(/_([a-z0-9])/g, (_, c) => c.toUpperCase())
	.replace(/^get([A-Z])/, (_, c) => c.toLowerCase());

const tokens = code => (code.match(/[A-Za-z_]\w*|\d+\.?\d*|[-+*\/<>=!%]=?/g) ?? [])
	.filter(token => !KEYWORDS.has(token)).map(plain);

function cppLocals (code) {
	const names = new Set();
	for (const [, list] of code.matchAll(/\b(?:float|int|size_t|bool)\s*[*&]?\s*([^;(){}]+?)(?=[;)])/g))
		for (const item of list.split(",")) {
			const name = item.trim().match(/^[*&]?\s*([a-zA-Z_]\w*)/);
			if (name) names.add(plain(name[1]));
		}
	return names;
}

function rustLocals (code) {
	const names = new Set();
	for (const [, name] of code.matchAll(/\blet\s+(?:mut\s+)?([a-z_]\w*)/g)) names.add(plain(name));
	for (const [, list] of code.matchAll(/\blet\s+\(([^)]*)\)/g))
		for (const name of list.split(",")) names.add(plain(name.trim().replace(/^mut\s+/, "")));
	for (const [, name] of code.matchAll(/\b([a-z_]\w*)\s*:\s*&?(?:mut )?(?:\[?f32|i32|usize|bool)/g)) names.add(plain(name));
	return names;
}

function commonSubsequence (a, b) {
	let previous = new Uint32Array(b.length + 1);
	for (const token of a) {
		const row = new Uint32Array(b.length + 1);
		for (let j = 0; j < b.length; j++) row[j + 1] = token === b[j] ? previous[j] + 1 : Math.max(previous[j + 1], row[j]);
		previous = row;
	}
	return previous[b.length];
}

const share = (cpp, rust) => Math.round(commonSubsequence(tokens(cpp), tokens(rust)) / tokens(cpp).length * 100) + "%";

console.log("| function | " + crates.map(c => c + ": locals, tokens").join(" | ") + " |");
console.log("|---|" + "---|".repeat(crates.length));
const bodies = {};
for (const [name, [cpp, ...candidates]] of Object.entries(functions)) {
	const original = functionBody(cppDir, cpp), locals = [...cppLocals(original)];
	const cells = candidates.map((candidate, i) => {
		const body = functionBody(crateDirs[i], candidate), theirs = rustLocals(body);
		(bodies[name] ??= []).push(body);
		return locals.filter(n => theirs.has(n)).length + "/" + locals.length + ", " + share(original, body);
	});
	console.log("| " + [name, ...cells].join(" | ") + " |");
}
const physics = functionBody(cppDir, functions["physics update"][0]);
console.log("| unrelated: C++ physics, Rust IK | " + bodies["two-bone IK"].map(body => share(physics, body)).join(" | ") + " |");
