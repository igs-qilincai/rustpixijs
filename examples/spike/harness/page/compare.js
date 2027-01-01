// The scenes of src/live.rs with PixiJS, and how both are measured.

const WIDTH = 1024;
const HEIGHT = 768;
const COLUMNS = 8;
const PART = 16;

const color = (index) => [(index * 4) & 255, (255 - index * 3) & 255, 128, 255];
const positionX = (index, step) => (index * 7 + step) % WIDTH;
const positionY = (index) => (index * 13 + Math.floor(index / 97)) % HEIGHT;

function createTextures(PIXI, { textures, atlas, change }) {
    const image = (width, height, pixel) => {
        const resource = new Uint8Array(width * height * 4);
        for (let index = 0; index < width * height; index++) resource.set(pixel(index), index * 4);
        return new PIXI.BufferImageSource({ resource, width, height });
    };
    const list = Array.from({ length: textures }, (_, index) => index);
    if (!atlas) {
        return list.map((index) => {
            const side = change === 'textures' && index % 2 === 1 ? 16 : 8;
            return new PIXI.Texture({ source: image(side, side, () => color(index)) });
        });
    }
    const width = COLUMNS * PART;
    const part = (index) => Math.floor((index % width) / PART) + Math.floor(index / width / PART) * COLUMNS;
    const source = image(width, Math.ceil(textures / COLUMNS) * PART, (index) => color(part(index)));
    return list.map((index) => {
        const frame = new PIXI.Rectangle((index % COLUMNS) * PART, Math.floor(index / COLUMNS) * PART, PART, PART);
        return new PIXI.Texture({ source, frame });
    });
}

async function openPixi(backend, options, canvas) {
    const PIXI = await import('/pixi/pixi.min.mjs');
    const renderer = await PIXI.autoDetectRenderer({
        canvas,
        width: 600,
        height: 400,
        preference: backend,
        preferWebGLVersion: 2,
    });
    if (renderer.type !== PIXI.RendererType[backend.toUpperCase()]) throw new Error(`PixiJS did not use ${backend}`);
    const { sprites, blendRun = Infinity, groups = 1, change, spread, sized } = options;
    const textures = createTextures(PIXI, options);
    const target = PIXI.RenderTexture.create({ width: WIDTH, height: HEIGHT });
    const root = new PIXI.Container();
    const all = [];
    for (let group = 0; group < groups; group++) {
        const parent = groups > 1 ? root.addChild(new PIXI.Container({ isRenderGroup: true })) : root;
        for (let count = 0; count < Math.floor(sprites / groups); count++) {
            const index = all.length;
            const sprite = new PIXI.Sprite(textures[index % textures.length]);
            sprite.position.set(positionX(index, 0), positionY(index));
            if (Math.floor(index / blendRun) % 2 === 1) sprite.blendMode = 'add';
            if (sized) sprite.setSize(10, 12);
            all.push(parent.addChild(sprite));
        }
    }
    let step = 0;
    const changes = {
        nothing() {},
        positions: () => all.forEach((sprite, index) => (sprite.x = positionX(index, step))),
        textures: () =>
            all.forEach((sprite, index) => (sprite.texture = textures[((spread ? index : 0) + step) % textures.length])),
    };
    return {
        change() {
            step++;
            changes[change]();
        },
        // Part of render().
        update() {},
        render: () => renderer.render({ container: root, target, clear: true, clearColor: [0, 0, 0, 1] }),
        errors: () => [],
    };
}

async function openRpixi(build, backend, options, canvas) {
    const module = await load(build);
    const spike = await module.Spike.create(canvas, backend);
    const run = module.LiveRun.create(options);
    return {
        change: () => run.change(),
        update: () => run.update(),
        render: () => run.render(spike),
        errors: () => spike.takeErrors(),
    };
}

/**
 * `engine` is a build of the spike or `pixi`. All times are in milliseconds: `frame` for a whole one as fast as
 * possible, and medians of the time that each step takes on this thread.
 */
async function compare({ engine, backend, options, warmUp, frames }) {
    const canvas = newCanvas();
    const errors = [];
    const run =
        engine === 'pixi'
            ? await openPixi(backend, options, canvas)
            : await openRpixi(engine, backend, options, canvas);
    device?.addEventListener('uncapturederror', ({ error }) => errors.push(error.message));
    const steps = ['change', 'update', 'render'];
    const times = { change: [], update: [], render: [], cpu: [] };
    // Never more than two frames ahead of the GPU.
    const underWay = [];
    const drawAll = async (count) => {
        for (let frame = 0; frame < count; frame++) {
            const start = performance.now();
            let last = start;
            for (const step of steps) {
                run[step]();
                const now = performance.now();
                times[step].push(now - last);
                last = now;
            }
            times.cpu.push(last - start);
            underWay.push(finished(canvas, backend));
            if (underWay.length > 2) await underWay.shift();
        }
        await Promise.all(underWay.splice(0));
    };
    await drawAll(warmUp);
    for (const list of Object.values(times)) list.length = 0;
    drawCalls.count = 0;
    const start = performance.now();
    await drawAll(frames);
    const frame = (performance.now() - start) / frames;
    const draws = drawCalls.count / frames;

    errors.push(...run.errors());
    if (errors.length > 0) throw new Error(errors.join('; '));
    const median = (list) => list.sort((a, b) => a - b)[Math.floor(list.length / 2)];
    const medians = Object.fromEntries(Object.entries(times).map(([name, list]) => [name, median(list)]));
    return { ...medians, frame, draws };
}
