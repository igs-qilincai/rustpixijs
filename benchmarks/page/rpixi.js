// The side of rpixi: the web build of this crate.

export async function open(canvas, { backend, scene, count, params, antialias = false }) {
    const module = await import('/rpixi/benchmarks.js');
    await module.default();
    const bench = await module.Bench.open(canvas, backend, JSON.stringify({ scene, count, params, antialias }));
    return {
        change: (step) => bench.change(step),
        draw: () => bench.draw(),
        read: () => bench.read(),
        drawCalls: () => bench.drawCalls(),
        errors: () => bench.errors(),
        info: {},
    };
}
