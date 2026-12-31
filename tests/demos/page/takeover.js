// The first script of the page. It replaces the clock, the timers, the random numbers and the playback of videos, so
// that a demo advances only when `demoShell.frame` is called, and it keeps count of what is still loading.

(() => {
    const { errors = [], warnings = [] } = globalThis.demoWitness ?? {};
    const real = {
        setTimeout: setTimeout.bind(globalThis),
        requestAnimationFrame: requestAnimationFrame.bind(globalThis),
        now: performance.now.bind(performance),
    };

    const shell = {
        real,
        /** Milliseconds since the first step. Stands still while the demo loads. */
        time: 0,
        /** What witness.js notes. */
        errors,
        warnings,
        /** What was updated and drawn since the array was emptied: 'gsap' or 'draw'. */
        order: [],
        /** Family and URL of the fonts that the demo loads. */
        faces: [],
        /** Characters drawn with the 2D canvas, by the font family that came first. */
        glyphs: new Map(),
    };
    globalThis.demoShell = shell;

    // Clock ------------------------------------------------------------------------------------------------------

    performance.now = () => shell.time;
    Date.now = () => shell.time;

    let nextId = 1;
    let frames = new Map();
    globalThis.requestAnimationFrame = (callback) => {
        frames.set(nextId, callback);
        return nextId++;
    };
    globalThis.cancelAnimationFrame = (id) => {
        frames.delete(id);
    };

    const timers = new Map();
    const addTimer = (callback, delay, repeat, values) => {
        const interval = Math.max(Number(delay) || 0, 0);
        timers.set(nextId, { callback, values, due: shell.time + interval, interval: repeat ? interval : null });
        return nextId++;
    };
    globalThis.setTimeout = (callback, delay, ...values) => addTimer(callback, delay, false, values);
    globalThis.setInterval = (callback, delay, ...values) => addTimer(callback, Math.max(delay, 1), true, values);
    globalThis.clearTimeout = globalThis.clearInterval = (id) => {
        timers.delete(id);
    };

    shell.runTimers = () => {
        const end = shell.time;
        for (;;) {
            let next = null;
            for (const [id, timer] of timers) {
                if (timer.due <= end && (!next || timer.due < next[1].due)) next = [id, timer];
            }
            if (!next) break;
            const [id, timer] = next;
            shell.time = Math.max(timer.due, 0);
            if (timer.interval === null) timers.delete(id);
            else timer.due += timer.interval;
            timer.callback(...timer.values);
        }
        shell.time = end;
    };

    /** Runs the callbacks for the current time. New ones wait for the next frame. */
    shell.frame = () => {
        shell.runTimers();
        const current = frames;
        frames = new Map();
        for (const callback of current.values()) callback(shell.time);
    };

    // Random numbers ---------------------------------------------------------------------------------------------

    let state = 0;
    /** The rpixi versions of the demos use the same generator: mulberry32. */
    Math.random = () => {
        state = (state + 0x6d2b79f5) | 0;
        let value = Math.imul(state ^ (state >>> 15), state | 1);
        value ^= value + Math.imul(value ^ (value >>> 7), value | 61);
        return ((value ^ (value >>> 14)) >>> 0) / 4294967296;
    };
    shell.resetRandom = () => {
        state = 0x5eed;
    };
    shell.resetRandom();

    // Loading ----------------------------------------------------------------------------------------------------

    let pending = 0;
    const track = (promise) => {
        pending++;
        const done = () => {
            pending--;
        };
        promise.then(done, done);
        return promise;
    };
    const trackEvents = (target, ...events) =>
        track(
            new Promise((done) => {
                for (const event of events) target.addEventListener(event, done, { once: true });
            }),
        );
    const trackMethods = (type, ...names) => {
        for (const name of names) {
            const original = type?.prototype[name];
            if (!original) continue;
            type.prototype[name] = function (...values) {
                return track(original.apply(this, values));
            };
        }
    };

    for (const name of ['fetch', 'createImageBitmap']) {
        const original = globalThis[name];
        globalThis[name] = (...values) => track(original.apply(globalThis, values));
    }
    trackMethods(Response, 'arrayBuffer', 'blob', 'json', 'text');
    trackMethods(Blob, 'arrayBuffer', 'text');
    trackMethods(FontFace, 'load');
    trackMethods(HTMLImageElement, 'decode');
    trackMethods(OffscreenCanvas, 'convertToBlob');
    trackMethods(globalThis.GPU, 'requestAdapter');
    trackMethods(globalThis.GPUAdapter, 'requestDevice');
    trackMethods(globalThis.GPUBuffer, 'mapAsync');
    trackMethods(globalThis.GPUDevice, 'createRenderPipelineAsync', 'createComputePipelineAsync');

    for (const type of [HTMLImageElement, HTMLScriptElement]) {
        const { get, set } = Object.getOwnPropertyDescriptor(type.prototype, 'src');
        Object.defineProperty(type.prototype, 'src', {
            configurable: true,
            get,
            set(value) {
                if (value) trackEvents(this, 'load', 'error');
                set.call(this, value);
            },
        });
    }

    // Extracting a picture: demos wait for it with the ticker stopped.
    const toBlob = HTMLCanvasElement.prototype.toBlob;
    HTMLCanvasElement.prototype.toBlob = function (callback, ...rest) {
        track(
            new Promise((done) => {
                toBlob.call(
                    this,
                    (blob) => {
                        done();
                        callback(blob);
                    },
                    ...rest,
                );
            }),
        );
    };
    for (const name of ['readAsArrayBuffer', 'readAsDataURL', 'readAsText']) {
        const original = FileReader.prototype[name];
        FileReader.prototype[name] = function (blob, ...rest) {
            trackEvents(this, 'loadend');
            return original.call(this, blob, ...rest);
        };
    }

    const load = HTMLMediaElement.prototype.load;
    HTMLMediaElement.prototype.load = function () {
        // Not `emptied`: `load` itself causes it when something was loading before.
        if (this.src || this.firstElementChild) trackEvents(this, 'canplaythrough', 'error');
        return load.call(this);
    };

    // A video also starts to load when it gets a source.
    const appendChild = Node.prototype.appendChild;
    Node.prototype.appendChild = function (child) {
        if (this instanceof HTMLMediaElement && child instanceof HTMLSourceElement) {
            const failed = new Promise((done) => child.addEventListener('error', done, { once: true }));
            const ready = new Promise((done) => this.addEventListener('canplaythrough', done, { once: true }));
            track(Promise.race([failed, ready]));
        }
        return appendChild.call(this, child);
    };

    // HTML in canvas: the browser paints the elements at its next frame.
    const requestPaint = HTMLCanvasElement.prototype.requestPaint;
    if (requestPaint) {
        HTMLCanvasElement.prototype.requestPaint = function () {
            trackEvents(this, 'paint');
            return requestPaint.call(this);
        };
    }

    const { port1, port2 } = new MessageChannel();
    const turn = () =>
        new Promise((resolve) => {
            port1.onmessage = resolve;
            port2.postMessage(null);
        });

    /** Resolves when nothing is loading and everything that waited for it has run. */
    shell.settled = async (turns = 3) => {
        for (let quiet = 0; quiet < turns; quiet++) {
            await turn();
            if (pending > 0) {
                quiet = -1;
                // Leaves time to the rendering of the browser, which some of the events need.
                await new Promise((resolve) => real.setTimeout(resolve, 1));
            } else if (shell.time === 0) {
                shell.runTimers();
            }
        }
    };

    // Videos -----------------------------------------------------------------------------------------------------

    // They stay paused, and every frame seeks to the moment they would show.
    const playing = new Map();
    const media = HTMLMediaElement.prototype;
    media.play = function () {
        if (!playing.has(this)) {
            playing.set(this, { since: shell.time, from: this.currentTime, callbacks: new Map() });
            queueMicrotask(() => {
                this.dispatchEvent(new Event('play'));
                this.dispatchEvent(new Event('playing'));
            });
        }
        return Promise.resolve();
    };
    media.pause = function () {
        if (playing.delete(this)) this.dispatchEvent(new Event('pause'));
    };
    // The browser would play these on its own clock. PixiJS also calls `play` once they are ready.
    const setAttribute = Element.prototype.setAttribute;
    media.setAttribute = function (name, value) {
        if (name !== 'autoplay') setAttribute.call(this, name, value);
    };
    Object.defineProperty(media, 'paused', {
        configurable: true,
        get() {
            return !playing.has(this);
        },
    });
    HTMLVideoElement.prototype.requestVideoFrameCallback = function (callback) {
        playing.get(this)?.callbacks.set(nextId, callback);
        return nextId++;
    };
    HTMLVideoElement.prototype.cancelVideoFrameCallback = function (id) {
        playing.get(this)?.callbacks.delete(id);
    };

    shell.seekVideos = async () => {
        for (const [video, state] of playing) {
            const elapsed = state.from + (shell.time - state.since) / 1000;
            const time = video.loop ? elapsed % video.duration : Math.min(elapsed, video.duration);
            if (Math.abs(video.currentTime - time) > 1e-6) {
                const seeked = trackEvents(video, 'seeked');
                video.currentTime = time;
                await seeked;
            }
            const callbacks = [...state.callbacks.values()];
            state.callbacks.clear();
            for (const callback of callbacks) callback(shell.time, { mediaTime: video.currentTime });
        }
    };

    // Text -------------------------------------------------------------------------------------------------------

    // The font that demos.toml has for emoji. Without it, Chrome would take one of the system.
    const EMOJI = 'Noto Color Emoji';
    globalThis.FontFace = class extends FontFace {
        constructor(family, source, ...rest) {
            super(family, source, ...rest);
            shell.faces.push([family.replaceAll('"', ''), /url\(["']?([^"')]+)/.exec(source)?.[1]]);
        }
    };
    const query = new URLSearchParams(location.search);
    const isMeasured = query.get('measure') === '1';
    const isAsChrome = query.get('glyphs') === 'chrome';
    const scratch = new OffscreenCanvas(1, 1);
    const { fillText, strokeText } = OffscreenCanvasRenderingContext2D.prototype;
    const DRAW = { fillText, strokeText };
    const STYLE = { fillText: 'fillStyle', strokeText: 'strokeStyle' };
    const COPIED = ['font', 'fontKerning', 'fontStretch', 'fontVariantCaps', 'letterSpacing', 'wordSpacing', 'direction'];
    COPIED.push('textRendering', 'textAlign', 'textBaseline', 'lineWidth', 'lineJoin', 'lineCap', 'miterLimit');

    /**
     * Chrome on macOS makes strokes thicker the brighter a text is. rpixi draws them alike in every color, and so do all
     * pictures of PixiJS: this gives the glyphs of black text the color. `glyphs=chrome` switches it off. Where glyphs of a
     * transparent color overlap, Chrome would draw it twice. No demo has that.
     */
    const drawAsBlack = (target, name, values) => {
        const { width, height } = target.canvas;
        const transform = target.getTransform();
        const inverse = transform.inverse();
        scratch.width = width;
        scratch.height = height;
        const context = scratch.getContext('2d', { willReadFrequently: true });
        context.setTransform(transform);
        for (const property of COPIED) context[property] = target[property];
        context.fillStyle = context.strokeStyle = 'black';
        DRAW[name].apply(context, values);
        context.globalCompositeOperation = 'source-in';
        // Gradients and patterns are placed in the space of the text.
        context.fillStyle = target[STYLE[name]];
        context.beginPath();
        for (const [x, y] of [[0, 0], [width, 0], [width, height], [0, height]]) {
            const corner = inverse.transformPoint({ x, y });
            context.lineTo(corner.x, corner.y);
        }
        context.fill();
        target.save();
        target.resetTransform();
        target.drawImage(scratch, 0, 0);
        target.restore();
    };

    // The @font-face rules of the page also cover the generic names, but only when these are in quotes.
    for (const type of [CanvasRenderingContext2D, OffscreenCanvasRenderingContext2D]) {
        const { get, set } = Object.getOwnPropertyDescriptor(type.prototype, 'font');
        Object.defineProperty(type.prototype, 'font', {
            configurable: true,
            get,
            set(value) {
                const named = value.replace(
                    /(^|[\s,])(sans-serif|system-ui|serif|monospace)(?=\s*(,|$))/g,
                    '$1"$2"',
                );
                set.call(this, `${named}, "${EMOJI}"`);
            },
        });
        for (const name of isMeasured ? [] : ['fillText', 'strokeText']) {
            const original = type.prototype[name];
            type.prototype[name] = function (text, ...values) {
                const families = this.font.replace(/^.*?\d(?:px|pt|em)\s+/, '');
                const family = /(?:"([^"]+)"|([^\s",]+))\s*(?:,|$)/.exec(families);
                const key = family?.[1] ?? family?.[2] ?? this.font;
                if (!shell.glyphs.has(key)) shell.glyphs.set(key, new Set());
                // For the check that the fonts have all characters.
                for (const character of text) shell.glyphs.get(key).add(character);
                // Emoji have colors of their own.
                const isEmoji = /\p{Extended_Pictographic}/u.test(text);
                // For shadows, PixiJS draws a black text outside of the canvas, which `scratch` would not have.
                const isBlack = this[STYLE[name]] === '#000000';
                const { width, height } = this.canvas;
                if (isAsChrome || isEmoji || isBlack || width * height === 0) {
                    original.call(this, text, ...values);
                } else {
                    drawAsBlack(this, name, [text, ...values]);
                }
            };
        }
    }
})();
