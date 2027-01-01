// Waits for the GPU in the same way for both sides, without asking either of them.

const devices = [];

/** Remembers the devices that are opened from now on, and opens them with more features than they were asked for. */
export function watchDevices(features) {
    if (!globalThis.GPUAdapter) return;
    const { requestDevice } = GPUAdapter.prototype;
    GPUAdapter.prototype.requestDevice = async function (descriptor = {}) {
        const requiredFeatures = [...(descriptor.requiredFeatures ?? []), ...features];
        const device = await requestDevice.call(this, { ...descriptor, requiredFeatures });
        const seen = { device, errors: [], isDestroyed: false };
        device.addEventListener('uncapturederror', ({ error }) => seen.errors.push(error.message));
        device.lost.then(({ reason, message }) => {
            if (reason !== 'destroyed') seen.errors.push(`the device is lost: ${message}`);
        });
        devices.push(seen);
        return device;
    };
}

const { port1, port2 } = new MessageChannel();
port1.start();
let nextTask;

/** Resolves in another task, sooner than a timer would. Everyone who waits shares a message, so there is only one. */
function task() {
    nextTask ??= new Promise((resolve) => {
        const arrived = () => {
            nextTask = undefined;
            resolve();
        };
        port1.addEventListener('message', arrived, { once: true });
        port2.postMessage(null);
    });
    return nextTask;
}

/**
 * Waits without letting this thread sleep, because a processor that has slept is slower afterwards. Fences are waited for
 * like this anyway.
 */
export async function awake(promise) {
    let isDone = false;
    const end = () => (isDone = true);
    promise.then(end, end);
    while (!isDone) await task();
    return promise;
}

/**
 * Lets this thread sleep for a moment. Timers that are started by others take at least 4 ms after a few times, so this one
 * is started by a message.
 */
export async function nap() {
    await task();
    await new Promise((resolve) => setTimeout(resolve, 1));
}

export class Gpu {
    /** The one that the canvas is drawn with. PixiJS opens another one before, to find out whether it can. */
    device;
    #gl;

    constructor(canvas, backend) {
        // Returns the context that is there already.
        if (backend === 'webgl2') this.#gl = canvas.getContext('webgl2');
        else this.device = devices.at(-1)?.device;
        if (!this.#gl && !this.device) throw new Error(`there is no ${backend}`);
    }

    /**
     * Resolves when everything is done that was submitted so far.
     *
     * @param rest - what happens until a fence is asked again. Its status only changes between tasks
     */
    async finished(rest = task) {
        if (this.device) {
            await this.device.queue.onSubmittedWorkDone();
            return;
        }
        const gl = this.#gl;
        const sync = gl.fenceSync(gl.SYNC_GPU_COMMANDS_COMPLETE, 0);
        gl.flush();
        while (gl.getSyncParameter(sync, gl.SYNC_STATUS) !== gl.SIGNALED) {
            if (gl.isContextLost()) throw new Error('the context is lost');
            await rest();
        }
        gl.deleteSync(sync);
    }

    errors() {
        const errors = devices.flatMap((seen) => seen.errors);
        const code = this.#gl?.getError();
        if (code) errors.push(`WebGL error ${code}`);
        return errors;
    }
}
