// Draws random graphics with PixiJS and writes what it computed, for the test in mod.rs.
//
//     node upstream.mjs <path of pixi.mjs> <output> [number of cases] [seed]

import { createWriteStream } from 'node:fs';
import { pathToFileURL } from 'node:url';

const [pixi, output, count = '2000', seed = '1'] = process.argv.slice(2);
const PIXI = await import(pathToFileURL(pixi));

// Only the size of the textures matters here.
const canvasContext = {
    createLinearGradient: () => ({ addColorStop() {} }),
    createRadialGradient: () => ({ addColorStop() {} }),
    fillRect() {}, translate() {}, rotate() {}, scale() {},
};
PIXI.DOMAdapter.set({
    ...PIXI.DOMAdapter.get(),
    createCanvas: (width, height) => ({ width, height, getContext: () => canvasContext }),
});
console.warn = () => {};
// Copies in PixiJS share numbers and paths with the original, so transforming one changes the other. See "Paths inside of
// paths" in docs/DEVIATIONS.md.
PIXI.GraphicsPath.prototype.clone = function clone() {
    const copy = (value) => {
        if (value instanceof PIXI.GraphicsPath || value instanceof PIXI.Matrix) return value.clone();
        return Array.isArray(value) ? value.map(copy) : value;
    };
    const path = new PIXI.GraphicsPath();
    path.checkForHoles = this.checkForHoles;
    path.instructions = this.instructions.map(({ action, data }) => ({ action, data: copy(data) }));
    return path;
};

let state = Number(seed) >>> 0;
const random = () => {
    // mulberry32
    state = (state + 0x6d2b79f5) >>> 0;
    let t = state;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const chance = (probability) => random() < probability;
const integer = (min, max) => min + Math.floor(random() * (max - min + 1));
const pick = (list) => list[integer(0, list.length - 1)];

let onGrid = false;
let hasArcs = true;
const number = (min, max) => {
    const value = min + random() * (max - min);
    return Math.fround(onGrid ? Math.round(value / 10) * 10 : value);
};
const at = () => number(-200, 200);
const size = () => (chance(0.05) ? number(-20, 0) : number(0, 200));
const angle = () => Math.fround(chance(0.2) ? pick([0, 1, 2, 3, 4]) * Math.PI / 2 : (random() - 0.5) * 14);
const smoothness = () => (chance(0.8) ? undefined : Math.fround(random()));
const matrix = () => {
    if (chance(0.3)) return [1, 0, 0, 1, at(), at()];
    return [...Array(4)].map(() => Math.fround((random() - 0.5) * 4)).concat(at(), at());
};
const toMatrix = (values) => new PIXI.Matrix(...values);

const textures = [
    { width: 64, height: 32, frame: null, rotate: 0 },
    { width: 128, height: 128, frame: [16, 32, 40, 24], rotate: 0 },
    { width: 128, height: 64, frame: [8, 4, 20, 48], orig: [0, 0, 48, 20], rotate: 2 },
];
const makeTextures = () => textures.map(({ width, height, frame, orig, rotate }) => {
    const source = new PIXI.TextureSource({ width, height });
    return new PIXI.Texture({
        source,
        frame: frame ? new PIXI.Rectangle(...frame) : undefined,
        orig: orig ? new PIXI.Rectangle(...orig) : undefined,
        rotate,
    });
});

const flag = (value) => (value ? 1 : 0);
const optional = (value) => value ?? '-';

/// Returns the words for the test and the style for PixiJS.
function fill(images) {
    const color = integer(0, 0xffffff);
    const alpha = Math.fround(random());
    const space = pick(['local', 'global']);
    const isGlobal = flag(space === 'global');
    const kind = random();
    if (kind < 0.6) return [['color', color, alpha], { color, alpha }];
    if (kind < 0.75) {
        const index = integer(0, 2);
        const values = chance(0.5) ? matrix() : null;
        const style = { color, alpha, texture: images[index], textureSpace: space };
        if (values) style.matrix = toMatrix(values);
        return [['texture', color, alpha, index, isGlobal, ...(values ?? ['-'])], style];
    }
    if (kind < 0.85) {
        const index = integer(0, 2);
        const values = matrix();
        const pattern = new PIXI.FillPattern({ texture: images[index], repetition: 'repeat', textureSpace: space });
        pattern.setTransform(toMatrix(values));
        return [['pattern', alpha, isGlobal, ...values, index], { fill: pattern, alpha }];
    }
    const wrapMode = pick(['clamp-to-edge', 'repeat']);
    const textureSize = pick([64, 256]);
    const unit = () => (space === 'local' ? Math.fround(random()) : at());
    const options = { textureSpace: space, textureSize, wrapMode, colorStops: [{ offset: 0, color: 'red' }] };
    const words = [alpha, isGlobal, flag(wrapMode === 'repeat'), textureSize];
    if (chance(0.5)) {
        const [x0, y0, x1, y1] = [unit(), unit(), unit(), unit()];
        const gradient = new PIXI.FillGradient({
            type: 'linear', start: { x: x0, y: y0 }, end: { x: x1, y: y1 }, ...options,
        });
        return [['linear', ...words, x0, y0, x1, y1], { fill: gradient, alpha }];
    }
    const [x0, y0, r0, x1, y1] = [unit(), unit(), 0.125, unit(), unit()];
    const r1 = Math.fround(Math.abs(unit()) + 1);
    const gradient = new PIXI.FillGradient({
        type: 'radial', center: { x: x0, y: y0 }, innerRadius: r0, outerCenter: { x: x1, y: y1 }, outerRadius: r1,
        ...options,
    });
    return [['radial', ...words, x0, y0, r0, x1, y1, r1], { fill: gradient, alpha }];
}

function stroke(images) {
    const [words, style] = fill(images);
    const width = chance(0.15) ? pick([0, number(-20, 0)]) : Math.fround(random() * 30);
    const alignment = chance(0.6) ? 0.5 : pick([0, 1, 0.25]);
    const cap = pick(['butt', 'round', 'square']);
    const join = pick(['miter', 'round', 'bevel']);
    const miterLimit = pick([10, 2, 1]);
    const pixelLine = chance(0.1);
    return [
        [width, alignment, cap, join, miterLimit, flag(pixelLine), ...words],
        { ...style, width, alignment, cap, join, miterLimit, pixelLine },
    ];
}

function svgPath() {
    let data = `M ${at()} ${at()}`;
    let isClosed = false;
    for (let i = integer(1, 8); i > 0; i--) {
        // PixiJS cannot draw an arc after a closed line.
        const command = pick([...(isClosed || !hasArcs ? 'MmLlHhVvCcSsQqTtZz' : 'MmLlHhVvCcSsQqTtAaZz')]);
        isClosed = /z/i.test(command);
        const pairs = ({ m: 1, l: 1, t: 1, c: 3, s: 2, q: 2 }[command.toLowerCase()] ?? 0) * integer(1, 2);
        data += ` ${command}`;
        for (let j = 0; j < pairs; j++) data += ` ${at()},${at()}`;
        if (/[hv]/i.test(command)) data += ` ${at()}`;
        if (/a/i.test(command)) {
            data += ` ${number(0, 200)} ${number(0, 200)} ${number(-180, 180)} ${integer(0, 1)} ${integer(0, 1)}`;
            data += ` ${at()} ${at()}`;
        }
    }
    return data;
}

const shapes = {
    moveTo: () => [at(), at()],
    lineTo: () => [at(), at()],
    quadraticCurveTo: () => [at(), at(), at(), at(), smoothness()],
    bezierCurveTo: () => [at(), at(), at(), at(), at(), at(), smoothness()],
    arc: () => [at(), at(), size(), angle(), angle(), flag(chance(0.5))],
    arcTo: () => [at(), at(), at(), at(), size()],
    arcToSvg: () => [size(), size(), number(-180, 180), integer(0, 1), integer(0, 1), at(), at()],
    closePath: () => [],
    rect: () => [at(), at(), size(), size()],
    roundRect: () => [at(), at(), size(), size(), size()],
    circle: () => [at(), at(), size()],
    ellipse: () => [at(), at(), size(), size()],
    poly: () => [flag(chance(0.6)), ...[...Array(integer(1, 8))].flatMap(() => [at(), at()])],
    regularPoly: () => [at(), at(), size(), integer(1, 9), angle(), ...optionalMatrix()],
    roundPoly: () => [at(), at(), size(), integer(3, 9), size() / 8, angle()],
    roundShape: () => [
        size() / 4, flag(chance(0.5)), smoothness(),
        ...[...Array(integer(3, 7))].flatMap(() => [at(), at(), chance(0.5) ? undefined : size() / 4]),
    ],
    filletRect: () => [at(), at(), size(), size(), number(-60, 60)],
    chamferRect: () => [at(), at(), size(), size(), number(-10, 100), ...optionalMatrix()],
    star: () => [at(), at(), integer(2, 9), size(), chance(0.3) ? 0 : size(), angle()],
};
const optionalMatrix = () => (chance(0.3) ? matrix() : []);
const lines = ['moveTo', 'lineTo', 'lineTo', 'lineTo', 'quadraticCurveTo', 'bezierCurveTo', 'arc', 'arcTo', 'arcToSvg', 'closePath'];
const names = Object.keys(shapes);
const namesInPaths = ['moveTo', 'lineTo', 'lineTo', 'closePath', 'rect', 'circle', 'ellipse', 'poly', 'star'];

const transforms = {
    setTransform: () => matrix(),
    transform: () => matrix(),
    resetTransform: () => [],
    translate: () => [at(), at()],
    scale: () => [pick([1, 2, -1, 0.5]), pick([1, 2, -1, 0.5])],
    rotate: () => [angle()],
    save: () => [],
    restore: () => [],
};

function draw(context, name, values) {
    if (name === 'poly') context.poly(values.slice(1), values[0] === 1);
    else if (name === 'roundShape') {
        const [radius, quadratic, smooth, ...rest] = values;
        const points = [];
        for (let i = 0; i < rest.length; i += 3) points.push({ x: rest[i], y: rest[i + 1], radius: rest[i + 2] });
        context.roundShape(points, radius, quadratic === 1, smooth);
    }
    else if (name === 'arc') context.arc(...values.slice(0, 5), values[5] === 1);
    else if (name === 'setTransform' || name === 'transform') context[name](toMatrix(values));
    else if ((name === 'regularPoly' || name === 'chamferRect') && values.length > 5) {
        context[name](...values.slice(0, 5), toMatrix(values.slice(5)));
    }
    else context[name](...values);
}

const roundMatrix = (values) => {
    for (const key of ['a', 'b', 'c', 'd', 'tx', 'ty']) values[key] = Math.fround(values[key]);
    return values;
};
/// rpixi keeps paths with single precision. Doing the same here leaves only the differences that matter.
function roundPath(path) {
    const round = (value) => {
        if (typeof value === 'number') return Math.fround(value);
        if (value instanceof PIXI.Matrix) return roundMatrix(value.clone());
        if (value instanceof PIXI.GraphicsPath) return roundPath(value);
        return Array.isArray(value) ? value.map(round) : value;
    };
    for (const instruction of path.instructions) instruction.data = instruction.data.map(round);
    path._dirty = true;
    return path;
}
function roundContext(context) {
    roundMatrix(context._transform);
    roundPath(context._activePath);
}

/// Writes a path with others inside of it.
function nestedPath(depth) {
    const holes = flag(chance(0.5));
    write('startPath', holes);
    const path = new PIXI.GraphicsPath(undefined, holes === 1);
    for (let step = integer(1, 4); step > 0; step--) {
        if (depth < 3 && chance(0.3)) {
            const inner = nestedPath(depth + 1);
            const values = optionalMatrix();
            write('endPath', ...(values.length ? values : ['-']));
            path.addPath(inner, values.length ? toMatrix(values) : undefined);
            continue;
        }
        const name = pick(namesInPaths);
        const values = shapes[name]();
        write(name, ...values);
        draw(path, name, values);
    }
    return path;
}

/// Points at the vertices and on the edges between them
function pointsOnEdges(vertices, count) {
    const points = [];
    for (; count > 0 && vertices.length > 0; count--) {
        const first = integer(0, (vertices.length / 2) - 1) * 2;
        const second = chance(0.5) ? first : Math.min(first + 2, vertices.length - 2);
        const point = [0, 1].map((axis) => Math.fround((vertices[first + axis] + vertices[second + axis]) / 2));
        if (point.every(Number.isFinite)) points.push(point);
    }
    return points;
}

const out = createWriteStream(output);
const write = (...words) => out.write(`${words.join(' ')}\n`);
const list = (values) => Array.from(values, (value) => Number(Number(value).toPrecision(9)));

function writeBatches(kind, batches, geometry) {
    write(kind, batches.length);
    for (const batch of batches) {
        const isLine = flag(batch.topology === 'line-list');
        write('batch', isLine, batch.baseColor, batch.alpha);
        const { attributeOffset: first, attributeSize: vertices, indexOffset, indexSize } = batch;
        if (geometry) {
            write('positions', ...list(geometry.vertices.slice(first * 2, (first + vertices) * 2)));
            write('uvs', ...list(geometry.uvs.slice(first * 2, (first + vertices) * 2)));
            write('indices', ...geometry.indices.slice(indexOffset, indexOffset + indexSize).map((index) => index - first));
        }
        else {
            const { a, b, c, d, tx, ty } = batch.uvMatrix ?? {};
            write('vertices', ...list(batch.geometryData.vertices.slice(0, vertices * 10)));
            write('style', batch.lineWidth, batch.alignment, flag(batch.pixelLine));
            write('matrix', ...(batch.uvMatrix ? list([a, c, tx, b, d, ty]) : []));
            write('indices', ...batch.geometryData.indices.slice(0, indexSize));
        }
    }
}

const failures = new Map();
for (let index = 0; index < Number(count); index++) {
    onGrid = chance(0.3);
    hasArcs = chance(0.2);
    const images = makeTextures();
    const context = new PIXI.GraphicsContext();
    write('case', index);
    const useOnlyLines = chance(0.4);
    try {
        for (let step = integer(1, 6); step > 0; step--) {
            while (chance(0.4)) {
                const name = pick(Object.keys(transforms));
                const values = transforms[name]();
                write(name, ...values);
                draw(context, name, values);
                roundContext(context);
            }
            for (let shape = integer(1, useOnlyLines ? 8 : 3); shape > 0; shape--) {
                if (chance(0.1)) {
                    const data = svgPath();
                    const holes = flag(chance(0.5));
                    const values = chance(0.5) ? matrix() : null;
                    write('svgPath', holes, ...(values ?? ['-']), data);
                    const path = new PIXI.GraphicsPath(data, holes === 1);
                    roundPath(path);
                    if (values) roundPath(path.transform(toMatrix(values)));
                    context.path(path);
                    continue;
                }
                if (chance(0.05)) {
                    const path = nestedPath(1);
                    const values = optionalMatrix();
                    write('endPath', ...(values.length ? values : ['-']));
                    if (values.length) roundPath(path.transform(toMatrix(values)));
                    context.path(path);
                    continue;
                }
                const name = pick(useOnlyLines ? lines : names);
                if (name === 'arcToSvg') {
                    if (!hasArcs) continue;
                    // PixiJS cannot start with this arc.
                    const start = shapes.lineTo();
                    write('lineTo', ...start);
                    draw(context, 'lineTo', start);
                    roundContext(context);
                }
                const values = shapes[name]();
                write(name, ...values.map(optional));
                draw(context, name, values);
                roundContext(context);
            }
            const kind = random();
            if (kind < 0.45 || step === 1) {
                const [words, style] = fill(images);
                write('fill', ...words);
                context.fill(style);
            }
            else if (kind < 0.8) {
                const [words, style] = stroke(images);
                write('stroke', ...words);
                context.stroke(style);
            }
            else if (kind < 0.9) {
                write('cut');
                context.cut();
            }
            else {
                const values = [integer(0, 2), integer(0, 0xffffff), at(), at(), pick([0, size()]), pick([0, size()])];
                write('image', ...values);
                const [texture, tint, ...rest] = values;
                context.texture(images[texture], tint, ...rest);
            }
        }
        const { minX, minY, maxX, maxY } = context.bounds;
        const graphics = { batches: [], geometryData: { vertices: [], uvs: [], indices: [] } };
        PIXI.buildContextBatches(context, graphics);
        const smooth = [];
        // These are large, so only some of them are compared.
        const hasSmooth = index % 4 === 0;
        if (hasSmooth) PIXI.buildSmoothContextData(context, smooth);
        write('bounds', ...list([minX, minY, maxX, maxY]));
        const points = [...Array(24)].map(() => [
            number(minX - 5, maxX + 5) || 0, number(minY - 5, maxY + 5) || 0,
        ]).concat(pointsOnEdges(graphics.geometryData.vertices, 8));
        write('points', ...points.flat());
        write('hits', ...points.map(([x, y]) => flag(context.containsPoint({ x, y }))));
        writeBatches('batches', graphics.batches, graphics.geometryData);
        if (hasSmooth) writeBatches('smooth', smooth, null);
        else if (context.instructions[0]?.action === 'fill') {
            const values = matrix();
            const { path } = context.instructions[0].data;
            const mesh = PIXI.buildGeometryFromPath({ path, textureMatrix: toMatrix(values) });
            write('mesh', ...values);
            write('meshPositions', ...list(mesh.positions));
            write('meshUvs', ...list(mesh.uvs));
            write('meshIndices', ...mesh.indices);
        }
    }
    catch (error) {
        const reason = String(error.message).split('\n')[0];
        failures.set(reason, (failures.get(reason) ?? 0) + 1);
        write('failed', reason);
    }
    write('end');
}
out.end();
for (const [reason, times] of failures) console.log(`PixiJS failed ${times} times: ${reason}`);
