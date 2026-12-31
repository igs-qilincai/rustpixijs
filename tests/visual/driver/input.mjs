// Turns the input commands of `rpixi_visual::web::input` into DevTools protocol calls.

const MOUSE = { MouseMove: 'mouseMoved', MouseDown: 'mousePressed', MouseUp: 'mouseReleased' };
const TOUCH = {
    TouchStart: 'touchStart',
    TouchMove: 'touchMove',
    TouchEnd: 'touchEnd',
    TouchCancel: 'touchCancel',
};

export async function sendInput(page, text) {
    const { kind, ...input } = JSON.parse(text);
    const type = capitalize(kind);
    if (MOUSE[type]) {
        await page.send('Input.dispatchMouseEvent', { type: MOUSE[type], ...input });
    } else if (type === 'Wheel') {
        await page.send('Input.dispatchMouseEvent', { type: 'mouseWheel', ...input });
    } else if (TOUCH[type]) {
        const touchPoints = input.points ?? [];
        await page.send('Input.dispatchTouchEvent', { type: TOUCH[type], touchPoints });
    } else if (type === 'Viewport') {
        const { width, height, scale } = input;
        const metrics = { width, height, deviceScaleFactor: scale, mobile: false };
        await page.send('Emulation.setDeviceMetricsOverride', metrics);
    } else {
        throw new Error(`unknown input ${kind}`);
    }
}

function capitalize(text) {
    return text[0].toUpperCase() + text.slice(1);
}
