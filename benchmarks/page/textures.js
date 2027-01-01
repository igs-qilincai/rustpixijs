// Images that both sides compute, so that nothing has to be loaded. src/textures.rs has the same.

/** Width and height of each picture. */
export const SIDE = 16;
const COLUMNS = 8;

/** A disc without half transparent pixels, so it does not matter who multiplies with alpha. */
function pixel(index, x, y) {
    const [dx, dy] = [2 * x + 1 - SIDE, 2 * y + 1 - SIDE];
    if (dx * dx + dy * dy > SIDE * SIDE) return [0, 0, 0, 0];
    return [64 + ((index * 53) % 192), 64 + ((index * 97) % 192), 96 + x * 8, 255];
}

/** PixiJS would read the bytes in another order with WebGPU if it was not told the format. */
export const sourceOf = (PIXI, resource, width, height) =>
    new PIXI.BufferImageSource({ resource, width, height, format: 'rgba8unorm' });

/** Pictures that share one source, like those of a spritesheet. */
export function sheet(PIXI, count) {
    const width = COLUMNS * SIDE;
    const height = Math.ceil(count / COLUMNS) * SIDE;
    const resource = new Uint8Array(width * height * 4);
    for (let y = 0; y < height; y++) {
        for (let x = 0; x < width; x++) {
            const index = Math.floor(x / SIDE) + Math.floor(y / SIDE) * COLUMNS;
            resource.set(pixel(index, x % SIDE, y % SIDE), (y * width + x) * 4);
        }
    }
    const source = sourceOf(PIXI, resource, width, height);
    return Array.from({ length: count }, (_, index) => {
        const place = [(index % COLUMNS) * SIDE, Math.floor(index / COLUMNS) * SIDE];
        return new PIXI.Texture({ source, frame: new PIXI.Rectangle(...place, SIDE, SIDE) });
    });
}

/** Pictures with a source each, like files that are loaded one by one. */
export function singles(PIXI, count) {
    return Array.from({ length: count }, (_, index) => {
        const resource = new Uint8Array(SIDE * SIDE * 4);
        for (let y = 0; y < SIDE; y++) {
            for (let x = 0; x < SIDE; x++) resource.set(pixel(index, x, y), (y * SIDE + x) * 4);
        }
        return new PIXI.Texture({ source: sourceOf(PIXI, resource, SIDE, SIDE) });
    });
}
