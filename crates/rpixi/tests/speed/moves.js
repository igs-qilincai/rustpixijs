// Sends movements to a canvas, and returns how many microseconds the browser and the library need for one of them: the
// median of many rounds. Both rpixi and PixiJS are measured with this, see ../measure-events.mjs.
(canvas, moves, warmup, rounds) => {
    const times = [];
    for (let round = 0; round < warmup + rounds; round++) {
        const start = performance.now();
        for (let i = 0; i < moves; i++) {
            const way = i * 7;
            canvas.dispatchEvent(
                new PointerEvent('pointermove', {
                    // Never exactly at the edge of a node.
                    clientX: (way % 800) + 0.5,
                    clientY: ((Math.floor(way / 800) * 67) % 600) + 0.5,
                    pointerId: 1,
                    pointerType: 'mouse',
                    isPrimary: true,
                    bubbles: true,
                    cancelable: true,
                }),
            );
        }
        if (round >= warmup) times.push(((performance.now() - start) * 1000) / moves);
    }
    times.sort((a, b) => a - b);
    return times[times.length >> 1];
};
