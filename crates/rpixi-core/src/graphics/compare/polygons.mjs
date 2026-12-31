// Divides random polygons, or the outlines of large drawings, with the version of earcut in PixiJS. See polygons.rs.
//
// node polygons.mjs <pixi.mjs> random <file> [count] [seed] [part of a kind]
// node polygons.mjs <pixi.mjs> large <directory> [part of a name]
// node polygons.mjs <pixi.mjs> checksums
//
// A file contains for each polygon: whether earcut came to an end, the numbers of points, holes and indices, then the
// holes, indices and points. The points are doubles, everything else has 32 bits.

import { spawnSync } from 'node:child_process';
import { closeSync, mkdirSync, openSync, writeFileSync, writeSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { Script } from 'node:vm';

const [library, mode, target, ...options] = process.argv.slice(2);

let state = 1;
const random = () => {
    state = ((state * 1664525) + 1013904223) >>> 0;
    return state / 4294967296;
};
const integer = (end) => Math.floor(random() * end);
const TURN = Math.PI * 2;

/** Points around a center. `radius` depends on the angle and on the index. */
function ring(count, radius, [x, y] = [0, 0], turns = 1) {
    return Array.from({ length: count }, (_, index) => {
        const angle = index / count * turns * TURN;
        const distance = radius(angle, index);
        return [x + (Math.cos(angle) * distance), y + (Math.sin(angle) * distance)];
    });
}

class Writer {
    #file;
    #chunks = [];

    constructor(path) {
        this.#file = openSync(path, 'w');
    }

    add(isDone, points, holes, indices) {
        const numbers = Uint32Array.from([isDone ? 1 : 0, points.length / 2, holes.length, indices.length, ...holes]);
        this.#chunks.push(numbers, Uint32Array.from(indices), Float64Array.from(points));
        if (this.#chunks.length > 10000) this.#write();
    }

    #write() {
        const buffers = this.#chunks.map((chunk) => Buffer.from(chunk.buffer));
        writeSync(this.#file, Buffer.concat(buffers));
        this.#chunks = [];
    }

    close() {
        this.#write();
        closeSync(this.#file);
    }
}

const UNUSUAL = [NaN, Infinity, -Infinity, 3.4028234663852886e38, 1e-45, 0, -0, 1, 1e20];

/** Each kind returns an outline and its holes. */
const KINDS = {
    // Many of these touch or cross themselves, and some never end.
    'on a small grid': () => {
        const size = 2 + integer(integer(2) ? 3 : 9);
        const points = (count) => Array.from({ length: count }, () => [integer(size), integer(size)]);
        return [points(3 + integer(12)), ...Array.from({ length: integer(5) }, () => points(1 + integer(5)))];
    },
    'with many points on a grid': () => {
        const size = 3 + integer(10);
        const points = (count) => Array.from({ length: count }, () => [integer(size), integer(size)]);
        return [points(60 + integer(80)), ...Array.from({ length: integer(6) }, () => points(3 + integer(20)))];
    },
    'without an order': () => [Array.from({ length: 3 + integer(60) }, () => [random() * 100, random() * 100])],
    'with holes': () => {
        const rough = (radius, amount) => () => radius * (1 - (random() * amount));
        const hole = () => {
            const center = [(random() - 0.5) * 100, (random() - 0.5) * 100];
            return ring(3 + integer(12), rough(3 + (random() * 12), 0.5), center);
        };
        return [ring(3 + integer(200), rough(100, 0.3)), ...Array.from({ length: integer(12) }, hole)];
    },
    'with rows of holes': () => {
        const size = 1 + integer(9);
        const box = (x, y, right, bottom) => {
            const corners = [[x, y], [right, y], [right, bottom], [x, bottom]];
            return integer(2) ? corners : corners.reverse();
        };
        const holes = Array.from({ length: size * size }, (_, index) => {
            const [x, y] = [(index % size * 10) + integer(3), (Math.floor(index / size) * 10) + integer(3)];
            return box(x, y, x + 2 + integer(9), y + 2 + integer(9));
        });
        return [box(0, 0, size * 10, size * 10), ...holes.filter(() => integer(5))];
    },
    // These start at the same points, mostly with an unusual order.
    'with holes that meet': () => {
        const point = () => [integer(3) * 10, integer(3) * 10];
        const hole = () => {
            const start = point();
            const others = Array.from({ length: 1 + integer(3) }, () => [start[0] + integer(4), start[1] + integer(4) - 2]);
            return integer(3) ? [start, ...others] : [start, start, ...others];
        };
        return [[[-9, -9], [40, -9], [40, 40], [-9, 40]], ...Array.from({ length: 2 + integer(61) }, hole)];
    },
    'around a point': () => {
        const amount = random();
        return [ring(81 + integer(400), () => 100 * (1 - (random() * amount)), [0, 0], 1 + integer(4))];
    },
    'scribbled': () => {
        let [x, y] = [0, 0];
        const count = integer(10) ? 150 : 1500;
        return [Array.from({ length: 10 + integer(count) }, () => [x += random() - 0.5, y += random() - 0.5])];
    },
    'with equal points': () => {
        const points = [[0, 0]];
        for (let count = 3 + integer(40); count > 0; count--) {
            points.push(integer(3) ? [integer(5) * 1e4, integer(5) * 1e-3] : points.at(-1));
        }
        return [points];
    },
    'with unusual numbers': () => {
        const number = (chance) => (random() < chance ? UNUSUAL[integer(UNUSUAL.length)] : (random() * 50) - 25);
        const points = (count, chance) => Array.from({ length: count }, () => [number(chance), number(chance)]);
        const holes = Array.from({ length: integer(4) }, () => points(1 + integer(6), 0.05));
        return [points(3 + integer(120), 0.1), ...holes];
    },
};

const round = (rings) => rings.map((points) => points.flat().map(Math.fround));

async function writeRandom(count = 100000, seed = 1, part = '') {
    const { earcut } = await import(pathToFileURL(library));
    state = Number(seed);
    const kinds = Object.keys(KINDS).filter((name) => name.includes(part)).map((name) => KINDS[name]);
    const writer = new Writer(target);
    let results = [];
    globalThis.divideSome = () => {
        for (let number = 0; number < 200; number++) {
            const rings = round(kinds[number % kinds.length]());
            const holes = [];
            rings.slice(1).reduce((start, hole) => (holes.push(start), start + (hole.length / 2)), rings[0].length / 2);
            const result = { points: rings.flat(), holes, indices: null };
            results.push(result);
            result.indices = earcut(result.points, holes);
        }
    };
    // This is the only way to stop a function that never ends.
    const script = new Script('divideSome()');
    let [done, endless] = [0, 0];
    while (done < Number(count)) {
        try {
            script.runInThisContext({ timeout: 3000 });
        }
        catch (error) {
            // It is also endless if there are too many triangles for a list.
            if (error.code !== 'ERR_SCRIPT_EXECUTION_TIMEOUT' && !(error instanceof RangeError)) throw error;
            endless++;
        }
        for (const { points, holes, indices } of results) writer.add(indices !== null, points, holes, indices ?? []);
        done += results.length;
        results = [];
    }
    writer.close();
    console.log(`${done} polygons, earcut never ends for ${endless}`);
}

/** A line around a point that is rough at every scale and does not cross itself. */
function coast(count) {
    const waves = Array.from({ length: 9 }, (_, index) => [3 * (2 ** index), random() * 7, 120 / (1.9 ** index)]);
    const radius = (angle) => waves.reduce((sum, [f, phase, size]) => sum + (Math.sin((angle * f) + phase) * size), 1000);
    return ring(count, radius);
}
/** Like this, but it crosses itself. */
function fractal(levels, amount) {
    let points = ring(6, () => 1000);
    for (; levels > 0; levels--) {
        points = points.flatMap(([x, y], index) => {
            const [x2, y2] = points[(index + 1) % points.length];
            const shift = (random() - 0.5) * amount;
            return [[x, y], [((x + x2) / 2) - ((y2 - y) * shift), ((y + y2) / 2) + ((x2 - x) * shift)]];
        });
    }
    return points;
}
function lakes(count, size, radius) {
    const side = Math.ceil(Math.sqrt(count));
    const place = (index) => (index - (side / 2) + 0.5) * 1100 / side;
    const shore = () => radius * (0.7 + (0.3 * random()));
    return Array.from({ length: count }, (_, index) => {
        return ring(size, shore, [place(index % side), place(Math.floor(index / side))]);
    });
}
function windows(count) {
    const side = Math.ceil(Math.sqrt(count));
    const box = (x, y, size) => [[x, y], [x + size, y], [x + size, y + size], [x, y + size]];
    const holes = Array.from({ length: count }, (_, index) => {
        return box((index % side * 10) + 3, (Math.floor(index / side) * 10) + 3, 4);
    });
    return [box(0, 0, side * 10), ...holes];
}
function chart(count) {
    let value = 200;
    const points = Array.from({ length: count }, (_, index) => [index * 0.1, value += random() - 0.5]);
    return [...points, [count * 0.1, 5000], [0, 5000]];
}
function scribble(count, length) {
    let [x, y, angle] = [0, 0, 0];
    return Array.from({ length: count }, () => {
        angle += (random() - 0.5) * 1.2;
        x += (Math.cos(angle) * length) - (x * 0.002);
        y += (Math.sin(angle) * length) - (y * 0.002);
        return [x, y];
    });
}
function spiral(count) {
    const side = (offset) => Array.from({ length: count / 2 }, (_, index) => {
        const angle = index * 60 / (count / 2) * Math.PI;
        return [Math.cos(angle) * (offset + (angle * 5)), Math.sin(angle) * (offset + (angle * 5))];
    });
    return [...side(10), ...side(18).reverse()];
}
function comb(count) {
    const teeth = Array.from({ length: count / 4 }, (_, index) => {
        const [x, left, right] = [index * 4, 1000 + (random() * 500), 1000 + (random() * 500)];
        return [[x, 0], [x, left], [x + 2, right], [x + 2, 0]];
    });
    return [...teeth.flat(), [count, -10], [0, -10]];
}
const circle = (count) => ring(count, () => 1000);
const star = (count) => ring(count, () => 1000, [0, 0], (count - 1) / 2);
const petals = (count, turns) => ring(count, (angle) => Math.sin(angle * 0.37) * 1000, [0, 0], turns);
const wave = (count) => Array.from({ length: count }, (_, index) => [index * 0.1, Math.sin(index * 0.7) * 100]);
const scatter = (count) => Array.from({ length: count }, () => [random() * 1000, random() * 1000]);
const island = () => ring(1000, () => 1500);
const repeat = (count, make) => Array.from({ length: count }, make);

/** Drawings that somebody could want, or that at least look like them. Each is a list of polygons with holes. */
const DRAWINGS = {
    'circle 100k': () => [[circle(1e5)]],
    'circle 130k': () => [[circle(1.3e5)]],
    'circle 200k': () => [[circle(2e5)]],
    'circle 500k': () => [[circle(5e5)]],
    'circle 1M': () => [[circle(1e6)]],
    'coast 60k': () => [[coast(6e4)]],
    'coast 130k': () => [[coast(1.3e5)]],
    'coast 200k': () => [[coast(2e5)]],
    'coast 500k': () => [[coast(5e5)]],
    'fractal 6k': () => [[fractal(10, 0.6)]],
    'fractal 24k': () => [[fractal(12, 0.6)]],
    'fractal 98k': () => [[fractal(14, 0.6)]],
    'wild fractal 6k': () => [[fractal(10, 1.6)]],
    'wild fractal 24k': () => [[fractal(12, 1.6)]],
    'wild fractal 98k': () => [[fractal(14, 1.6)]],
    'map 60k, 100 lakes with 20': () => [[coast(6e4), ...lakes(100, 20, 20)]],
    'map 60k, 1000 lakes with 20': () => [[coast(6e4), ...lakes(1000, 20, 8)]],
    'map 20k, 500 lakes with 20': () => [[coast(2e4), ...lakes(500, 20, 12)]],
    'map 10k, 2000 lakes with 20': () => [[coast(1e4), ...lakes(2000, 20, 8)]],
    'map 200k, 2000 lakes with 50': () => [[coast(2e5), ...lakes(2000, 50, 8)]],
    '2500 windows': () => [windows(2500)],
    '3000 windows': () => [windows(3000)],
    '5000 windows': () => [windows(5000)],
    '10000 windows': () => [windows(10000)],
    '20000 windows': () => [windows(20000)],
    'cheese, 250 holes with 200': () => [[island(), ...lakes(250, 200, 20)]],
    'cheese, 1000 holes with 32': () => [[island(), ...lakes(1000, 32, 10)]],
    'cheese, 3000 holes with 32': () => [[island(), ...lakes(3000, 32, 6)]],
    'area chart 100k': () => [[chart(1e5)]],
    'area chart 300k': () => [[chart(3e5)]],
    'area chart 1M': () => [[chart(1e6)]],
    'wave 80k': () => [[wave(8e4)]],
    'wave 200k': () => [[wave(2e5)]],
    'wave 1M': () => [[wave(1e6)]],
    'random 1200': () => [[scatter(1200)]],
    'random 1500': () => [[scatter(1500)]],
    'random 2000': () => [[scatter(2000)]],
    'random 3000': () => [[scatter(3000)]],
    'random 5000': () => [[scatter(5000)]],
    'scribble 2k': () => [[scribble(2000, 10)]],
    'scribble 5k': () => [[scribble(5000, 10)]],
    'scribble 10k': () => [[scribble(10000, 10)]],
    'scribble 20k': () => [[scribble(20000, 10)]],
    'fine scribble 20k': () => [[scribble(20000, 2)]],
    'star 501': () => [[star(501)]],
    'star 1001': () => [[star(1001)]],
    'star 2001': () => [[star(2001)]],
    'petals 2k': () => [[petals(2000, 20)]],
    'petals 10k': () => [[petals(10000, 40)]],
    'petals 40k': () => [[petals(40000, 40)]],
    'spiral 20k': () => [[spiral(2e4)]],
    'spiral 200k': () => [[spiral(2e5)]],
    'comb 20k': () => [[comb(2e4)]],
    'comb 100k': () => [[comb(1e5)]],
    '20 circles 50k': () => repeat(20, () => [circle(5e4)]),
    '200 coasts 10k': () => repeat(200, () => [coast(1e4)]),
    '300 coasts 5k, 20 lakes': () => repeat(300, () => [coast(5000), ...lakes(20, 20, 20)]),
    '1000 times 100 windows': () => repeat(1000, () => windows(100)),
};

async function writeDrawing(name, path) {
    const { GraphicsContext, buildContextBatches } = await import(pathToFileURL(library));
    const polygons = DRAWINGS[name]().map(round);
    const start = performance.now();
    const context = new GraphicsContext();
    for (const [outline, ...holes] of polygons) {
        context.poly(outline, true).fill(0xff0000);
        for (const hole of holes) context.poly(hole, true);
        if (holes.length) context.cut();
    }
    const geometryData = { vertices: [], uvs: [], indices: [] };
    const graphics = { batches: [], geometryData };
    buildContextBatches(context, graphics);
    console.log((performance.now() - start).toFixed(1));
    const writer = new Writer(path);
    polygons.forEach(([outline, ...others], index) => {
        const holes = [];
        others.reduce((first, hole) => (holes.push(first), first + (hole.length / 2)), outline.length / 2);
        const { indexOffset, indexSize, attributeOffset } = graphics.batches[index];
        const indices = geometryData.indices.slice(indexOffset, indexOffset + indexSize);
        const points = new Float64Array(outline.length + others.reduce((sum, hole) => sum + hole.length, 0));
        [outline, ...others].reduce((first, list) => (points.set(list, first), first + list.length), 0);
        writer.add(true, points, holes, indices.map((vertex) => vertex - attributeOffset));
    });
    writer.close();
}

function writeLarge(part = '') {
    mkdirSync(target, { recursive: true });
    Object.keys(DRAWINGS).forEach((name, index) => {
        if (!name.includes(part)) return;
        const path = join(target, `${String(index).padStart(2, '0')} ${name}`);
        const limits = ['--stack-size=60000', '--max-old-space-size=8000'];
        const args = [...limits, import.meta.filename, library, 'drawing', `${path}.polygons`, name];
        const { status, stdout, error } = spawnSync(process.execPath, args, { encoding: 'utf8', timeout: 120000 });
        const result = status === 0 ? stdout.trim() : `failed ${error?.code ?? ''}`;
        writeFileSync(`${path}.txt`, result);
        console.log(`${name}: ${result}`);
    });
}

/** For the test in build/earcut/tests.rs, which makes the same polygons. */
async function printChecksums() {
    const { earcut } = await import(pathToFileURL(library));
    let seed = 1;
    const below = (end) => {
        seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
        return (seed >>> 16) % end;
    };
    const ring = (count, number) => Array.from({ length: count }, () => [number(), number()]);
    const frame = (left, top, right, bottom) => [[left, top], [right, top], [right, bottom], [left, bottom]];
    const kinds = {
        'on a small grid': () => {
            const size = 2 + below(8);
            const rings = [ring(3 + below(12), () => below(size))];
            for (let left = below(5); left > 0; left--) rings.push(ring(1 + below(5), () => below(size)));
            return rings;
        },
        'without an order': () => [ring(3 + below(150), () => below(1000) * 0.1)],
        'scribbled': () => {
            let [x, y] = [0, 0];
            return [ring(10 + below(300), () => (below(101) - 50) * 0.1).map((step) => [x += step[0], y += step[1]])];
        },
        'with rows of holes': () => {
            const size = 1 + below(9);
            const rings = [frame(0, 0, size * 10, size * 10)];
            for (let index = 0; index < size * size; index++) {
                const left = (index % size * 10) + below(3);
                const top = (Math.floor(index / size) * 10) + below(3);
                const right = left + 2 + below(9);
                const hole = frame(left, top, right, top + 2 + below(9));
                if (below(2) === 0) hole.reverse();
                if (below(5) !== 0) rings.push(hole);
            }
            return rings;
        },
        'with holes that meet': () => {
            const rings = [frame(-9, -9, 40, 40)];
            for (let left = 2 + below(61); left > 0; left--) {
                const [x, y] = [below(3) * 10, below(3) * 10];
                const others = ring(1 + below(3), () => below(4)).map((other) => [x + other[0], y + other[1] - 2]);
                rings.push(below(3) === 0 ? [[x, y], [x, y], ...others] : [[x, y], ...others]);
            }
            return rings;
        },
        'with unusual numbers': () => {
            const number = () => (below(10) === 0 ? UNUSUAL[below(9)] : below(50) - 25);
            const rings = [ring(3 + below(120), number)];
            for (let left = below(4); left > 0; left--) rings.push(ring(1 + below(6), number));
            return rings;
        },
    };
    for (const [name, make] of Object.entries(kinds)) {
        let checksum = 0x811c9dc5;
        for (let number = 0; number < 300; number++) {
            const rings = make();
            const holes = [];
            rings.reduce((start, hole) => (holes.push(start), start + hole.length), 0);
            const triangles = earcut(rings.flat(2), holes.slice(1));
            for (const value of [triangles.length, ...triangles]) checksum = Math.imul(checksum ^ value, 16777619);
        }
        console.log(`${name}: ${(checksum >>> 0).toLocaleString('en').replaceAll(',', '_')}`);
    }
}

if (mode === 'checksums') await printChecksums();
else if (mode === 'random') await writeRandom(...options);
else if (mode === 'large') writeLarge(...options);
else await writeDrawing(options[0], target);
