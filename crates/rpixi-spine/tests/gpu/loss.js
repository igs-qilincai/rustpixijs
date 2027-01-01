/** The same canvas can be used again after the browser reports that its context is back. */
export async function loseAndRestore(canvas) {
    const gl = canvas.getContext('webgl2');
    const extension = gl.getExtension('WEBGL_lose_context');
    if (!extension) throw new Error('WEBGL_lose_context is missing');
    const events = new AbortController();
    const options = { once: true, signal: events.signal };
    let timer;
    try {
        await new Promise((resolve, reject) => {
            timer = setTimeout(() => reject(new Error('the WebGL context did not return')), 5000);
            canvas.addEventListener('webglcontextrestored', resolve, options);
            canvas.addEventListener('webglcontextlost', (event) => {
                event.preventDefault();
                setTimeout(() => extension.restoreContext(), 0);
            }, options);
            extension.loseContext();
        });
    } finally {
        clearTimeout(timer);
        events.abort();
    }
}

export function nextTurn() {
    return new Promise((resolve) => setTimeout(resolve, 5));
}
