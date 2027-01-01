// Many Graphics. src/live/graphics.rs has the same with rpixi.

const WIDTH = 1024;
const HEIGHT = 768;

const SMALL = { shapes: 1 };
// Too many vertices for the batches of PixiJS. On WebGPU, it fails with more than 2046 of them in a frame.
const LARGE = { shapes: 32, graphics: 200 };
export const CASES = {
    'static, small': { ...SMALL, graphics: 20_000, change: 'nothing' },
    'static, large': { ...LARGE, change: 'nothing' },
    'all move, small': { ...SMALL, graphics: 20_000, change: 'positions' },
    'all move, small, one context': { ...SMALL, graphics: 20_000, change: 'positions', shared: true },
    'all move, large, one context': { ...LARGE, change: 'positions', shared: true },
    'drawn again, small': { ...SMALL, graphics: 2000, change: 'shapes' },
    'drawn again, large': { ...LARGE, change: 'shapes' },
    'drawn again, a single one': { shapes: 2000, graphics: 1, change: 'shapes' },
};

const color = (index) => (((index * 4) & 255) << 16) | ((255 - ((index * 3) % 256)) << 8) | 128;
const positionX = (index, step) => (index * 7 + step) % WIDTH;
const positionY = (index) => (index * 13 + Math.floor(index / 97)) % HEIGHT;

function draw(context, index, shapes, step) {
    const size = 8 + (step % 8);
    for (let shape = 0; shape < shapes; shape++) {
        const x = (shape % 8) * 12;
        const y = Math.floor(shape / 8) * 12;
        if ((index + shape) % 2 === 0) {
            context.circle(x, y, size / 2).fill(color(index + shape));
        } else {
            context.rect(x, y, size, size).fill(color(index + shape)).stroke({ width: 2, color: 0xffffff });
        }
    }
}

export function create({ PIXI, root }, { graphics, shapes, shared, change }) {
    const nodes = [];
    const contexts = [];
    for (let index = 0; index < graphics; index++) {
        if (index === 0 || !shared) {
            const context = new PIXI.GraphicsContext();
            draw(context, index, shapes, 0);
            contexts.push(context);
        }
        const node = new PIXI.Graphics(contexts.at(-1));
        node.position.set(positionX(index, 0), positionY(index));
        nodes.push(root.addChild(node));
    }
    const changes = {
        nothing() {},
        positions: (step) => nodes.forEach((node, index) => (node.x = positionX(index, step))),
        shapes: (step) => contexts.forEach((context, index) => draw(context.clear(), index, shapes, step)),
    };
    return changes[change];
}
