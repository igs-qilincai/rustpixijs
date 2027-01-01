// How a scene is measured with rpixi and with PixiJS. Each file in scenes has the cases of one kind of scene, and
// `create`, which fills `root` and returns what an application does before each frame.

const WIDTH = 1024;
const HEIGHT = 768;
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
    const target = PIXI.RenderTexture.create({ width: WIDTH, height: HEIGHT });
    const root = new PIXI.Container();
    const { create } = await import(`/scenes/${options.scene}.mjs`);
    const change = await create({ PIXI, renderer, root }, options);
    let step = 0;
    return {
        change: () => change(++step),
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
