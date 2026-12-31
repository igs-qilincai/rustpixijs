// For the pages of both sides.

/** Answers requests to other hosts with local files from now on. */
export async function registerWorker() {
    if (navigator.serviceWorker.controller) return;
    const controlled = new Promise((resolve) => {
        navigator.serviceWorker.addEventListener('controllerchange', resolve, { once: true });
    });
    await navigator.serviceWorker.register('/sw.js');
    await controlled;
}

const surface = document.createElement('canvas');

/** What a canvas shows. Has to be called in the task that has drawn it. */
export function readCanvas(canvas) {
    const { width, height } = canvas;
    if (surface.width !== width) surface.width = width;
    if (surface.height !== height) surface.height = height;
    const context = surface.getContext('2d', { willReadFrequently: true });
    context.clearRect(0, 0, width, height);
    context.drawImage(canvas, 0, 0);
    return context.getImageData(0, 0, width, height).data;
}
