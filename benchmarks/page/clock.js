// The clocks of the browser, as they are when this runs. The pages of demos replace them afterwards.

export const now = performance.now.bind(performance);
const setTimer = setTimeout.bind(globalThis);
const requestFrame = requestAnimationFrame.bind(globalThis);

export const pause = (ms) => new Promise((resolve) => setTimer(resolve, ms));

const { port1, port2 } = new MessageChannel();
port1.start();

/** Lets one other task run, and resolves in the next. */
export function turn() {
    return new Promise((resolve) => {
        port1.addEventListener('message', resolve, { once: true });
        port2.postMessage(null);
    });
}

/** How often the display is refreshed, and the longest pause. `null` if it is not refreshed at all. */
export async function watchDisplay() {
    const nextFrame = () =>
        new Promise((resolve) => {
            requestFrame(resolve);
            setTimer(resolve, 2000);
        });
    let before = await nextFrame();
    const times = [];
    for (let i = 0; i < 30; i++) {
        const time = await nextFrame();
        if (time === undefined) return null;
        times.push(time - before);
        before = time;
    }
    times.sort((a, b) => a - b);
    return { hz: 1000 / times[15], longestMs: times[29] };
}
