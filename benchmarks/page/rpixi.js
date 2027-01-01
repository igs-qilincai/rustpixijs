// The side of rpixi: the web build of this crate.

export async function open(canvas, { backend, scene, count, params, metric, antialias = false }, files) {
    const module = await import('/rpixi/benchmarks.js');
    await module.default();
    const own = new module.Files();
    for (const [name, content] of Object.entries(files)) own.add(name, content);
    const options = JSON.stringify({ scene, count, params, antialias, suspendGc: metric !== 'picture' });
    const bench = await module.Bench.open(canvas, backend, options, own);
    return {
        change: (step) => bench.change(step),
        draw: () => bench.draw(),
        read: () => bench.read(),
        blocks: () => JSON.parse(bench.blocks()),
        drawCalls: () => bench.drawCalls(),
        errors: () => bench.errors(),
        info: { texturesPerBatch: module.texturesPerBatch(), scheduledGc: bench.scheduledGc() },
    };
}
