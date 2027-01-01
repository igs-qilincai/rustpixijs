// Moves the pointer over the canvas, in the same way for both sides.

import { SIZE } from '/page/size.js';

const MOVES = 100;

export function create(canvas) {
    return (step) => {
        for (let index = 0; index < MOVES; index++) {
            const way = ((step - 1) * MOVES + index) * 7;
            canvas.dispatchEvent(
                new PointerEvent('pointermove', {
                    // Never exactly at the edge of a node.
                    clientX: (way % SIZE[0]) + 0.5,
                    clientY: ((Math.floor(way / SIZE[0]) * 67) % SIZE[1]) + 0.5,
                    pointerId: 1,
                    pointerType: 'mouse',
                    isPrimary: true,
                    bubbles: true,
                    cancelable: true,
                }),
            );
        }
    };
}
