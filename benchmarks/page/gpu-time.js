// Lets the GPU note when each render or compute pass begins and ends, whoever makes them. Only possible with WebGPU.

/** As many as a set can have. */
const QUERIES = 4096;
/** Metal fails to create more than 32 sets. So these are never more than half of them, and a frame. */
const MOST_PASSES = 32_768;

/** Has to be called before a renderer is opened. Nothing is noted until `start()`. */
export function timePasses() {
    let isNoting = false;
    let sets = [];
    /** Two queries for each pass since the last `take()`, and the frame that it belongs to. */
    let passes = [];
    let frame = 0;
    const nextQueries = (device) => {
        const index = (passes.length * 2) % QUERIES;
        if (index === 0) sets.push(device.createQuerySet({ type: 'timestamp', count: QUERIES }));
        passes.push(frame);
        return { querySet: sets.at(-1), beginningOfPassWriteIndex: index, endOfPassWriteIndex: index + 1 };
    };
    const owners = new WeakMap();
    const { createCommandEncoder } = GPUDevice.prototype;
    GPUDevice.prototype.createCommandEncoder = function (...args) {
        const encoder = createCommandEncoder.apply(this, args);
        owners.set(encoder, this);
        return encoder;
    };
    for (const name of ['beginRenderPass', 'beginComputePass']) {
        const begin = GPUCommandEncoder.prototype[name];
        GPUCommandEncoder.prototype[name] = function (descriptor) {
            if (!isNoting) return begin.call(this, descriptor);
            if (descriptor?.timestampWrites) throw new Error('the pass already has timestamps');
            return begin.call(this, { ...descriptor, timestampWrites: nextQueries(owners.get(this)) });
        };
    }

    return {
        /** Not before the warm-up is over, which would need more sets of queries than a device can have. */
        start: () => (isNoting = true),
        nextFrame: () => frame++,
        /** Whether `take()` has to be called before the next frame. */
        isFull: () => passes.length >= MOST_PASSES,
        /** What was noted since the last time. Only called when the GPU has done all of it. */
        async take(device) {
            const [current, noted] = [sets, passes];
            [sets, passes, frame] = [[], [], 0];
            const times = [];
            for (const [i, set] of current.entries()) {
                const count = Math.min(QUERIES, noted.length * 2 - i * QUERIES);
                const size = count * 8;
                const { QUERY_RESOLVE, COPY_SRC, COPY_DST, MAP_READ } = GPUBufferUsage;
                const resolved = device.createBuffer({ size, usage: QUERY_RESOLVE | COPY_SRC });
                const readable = device.createBuffer({ size, usage: COPY_DST | MAP_READ });
                const encoder = device.createCommandEncoder();
                encoder.resolveQuerySet(set, 0, count, resolved, 0);
                encoder.copyBufferToBuffer(resolved, 0, readable, 0, size);
                device.queue.submit([encoder.finish()]);
                await readable.mapAsync(GPUMapMode.READ);
                times.push(...new BigUint64Array(readable.getMappedRange()));
                for (const old of [set, resolved, readable]) old.destroy();
            }
            return noted.map((frame, i) => ({ frame, begin: times[i * 2], end: times[i * 2 + 1] }));
        },
    };
}

/**
 * Milliseconds that the GPU worked for each frame. Passes can overlap, also with those of the frame before, so only the
 * time counts that was not there already. The sum is the time in which the GPU did anything at all.
 */
export function timesOfFrames(passes, frames) {
    const times = new Array(frames).fill(0);
    let covered = 0n;
    // A mipmap pass can be recorded later and submitted first. Keep the frame order, then use the GPU clock.
    const ordered = passes.toSorted((a, b) => a.frame - b.frame || Number(a.begin - b.begin));
    for (const { frame, begin, end } of ordered) {
        if (end < begin) throw new Error('a pass ended before it began');
        const from = begin > covered ? begin : covered;
        if (end > from) {
            times[frame] += Number(end - from) / 1e6;
            covered = end;
        }
    }
    return times;
}
