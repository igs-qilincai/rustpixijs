// GSAP, with a note of when it updates its animations. `gsap.ticker.add` would be simpler, but one more listener
// keeps the ticker of GSAP from going to sleep.

import { gsap } from '/reference/npm/gsap/index.js';

export * from '/reference/npm/gsap/index.js';
export { default } from '/reference/npm/gsap/index.js';

const { globalTimeline } = gsap;
const { render } = globalTimeline;

globalTimeline.render = function (...values) {
    demoShell.order.push('gsap');
    return render.apply(this, values);
};
