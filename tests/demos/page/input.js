// Turns the input script of a demo into DOM events. They go to the element at that place, as those of a real pointer
// would, but arrive exactly between two frames.

export class Pointer {
    #scale;
    #x = -1;
    #y = -1;
    #buttons = 0;
    #over = null;

    /** @param scale - makes the pointer hit the first copy of an enlarged demo */
    constructor(scale) {
        this.#scale = scale;
    }

    /** @param event - an entry of `input` in demos.toml */
    apply(event, step) {
        const { kind, x, y, target, value } = event;
        if (kind === 'set' || kind === 'click') {
            const element = document.querySelector(target);
            if (!element) throw new Error(`there is no element ${target}`);
            if (kind === 'click') {
                element.click();
                return;
            }
            element.value = value;
            // HTML in canvas: otherwise the browser decides when the canvas learns of the change.
            element.closest('canvas')?.requestPaint?.();
            element.dispatchEvent(new Event('input', { bubbles: true }));
            element.dispatchEvent(new Event('change', { bubbles: true }));
            return;
        }
        if (x !== undefined) {
            const progress = event.until ? (step - event.step) / (event.until - event.step) : 0;
            const [toX, toY] = event.to ?? [x, y];
            this.#move(x + (toX - x) * progress, y + (toY - y) * progress);
        }
        if (kind === 'down' || kind === 'tap') this.#press();
        if (kind === 'up' || kind === 'tap') this.#release();
        if (!['move', 'down', 'up', 'tap'].includes(kind)) throw new Error(`unknown input ${kind}`);
    }

    #move(x, y) {
        const before = [this.#x, this.#y];
        this.#x = x * this.#scale;
        this.#y = y * this.#scale;
        const movement = this.#over ? [this.#x - before[0], this.#y - before[1]] : [0, 0];
        const target = document.elementFromPoint(this.#x, this.#y) ?? document.body;
        if (target !== this.#over) {
            if (this.#over) this.#send(this.#over, ['out', 'leave']);
            this.#over = target;
            this.#send(target, ['over', 'enter']);
        }
        this.#send(target, ['move'], { movementX: movement[0], movementY: movement[1] });
    }

    #press() {
        this.#buttons = 1;
        this.#send(this.#over, ['down'], { button: 0, detail: 1 });
    }

    #release() {
        this.#buttons = 0;
        this.#send(this.#over, ['up'], { button: 0, detail: 1 });
        this.#dispatch(this.#over, PointerEvent, 'click', { button: 0, detail: 1 });
    }

    #send(target, names, init) {
        for (const name of names) {
            this.#dispatch(target, PointerEvent, `pointer${name}`, { button: -1, ...init });
            this.#dispatch(target, MouseEvent, `mouse${name}`, { button: 0, ...init });
        }
    }

    #dispatch(target, Type, name, init) {
        const position = { clientX: this.#x, clientY: this.#y, screenX: this.#x, screenY: this.#y };
        const bubbles = !/enter|leave/.test(name);
        const pointer = { pointerId: 1, pointerType: 'mouse', isPrimary: true, pressure: this.#buttons ? 0.5 : 0 };
        const common = { bubbles, cancelable: bubbles, composed: true, view: window, buttons: this.#buttons };
        target.dispatchEvent(new Type(name, { ...common, ...position, ...pointer, ...init }));
    }
}
