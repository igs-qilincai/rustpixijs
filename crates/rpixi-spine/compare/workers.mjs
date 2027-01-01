// Validate the command line before removing old results or starting a build.
export function workerCount(value) {
    const count = Number(value);
    if (!Number.isSafeInteger(count) || count < 1) throw new Error('--workers must be a positive integer');
    return count;
}

/** Own each worker from before startup until it has released all its resources, including on partial startup. */
export async function runWorkers(queue, count, create, compare) {
    const expected = queue.length;
    const all = [];
    let stopped = false;
    const work = async () => {
        const worker = create();
        try {
            await worker.open();
            while (!stopped && queue.length > 0) all.push(await compare(worker, queue.shift()));
        } catch (error) {
            stopped = true;
            throw error;
        } finally {
            await worker.close();
        }
    };
    const results = await Promise.allSettled(Array.from({ length: Math.min(count, expected) }, work));
    const failed = results.find(({ status }) => status === 'rejected');
    if (failed) throw failed.reason;
    if (all.length !== expected) throw new Error(`compared ${all.length} of ${expected} skeletons`);
    if (!all.some(({ shots }) => shots > 0)) throw new Error('no shots were compared');
    return all;
}
