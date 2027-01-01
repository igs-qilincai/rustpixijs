// Labels with the letters of a prepared font. rpixi.rs has the same with rpixi.

import { Random, numberOf } from '/page/random.js';
import { SIZE } from '/page/size.js';
import { sourceOf } from '/page/textures.js';

export function create({ PIXI, stage }, { count, params: { changes }, files }) {
    addFont(PIXI, files);
    const style = new PIXI.TextStyle({ fontFamily: 'Pixels', fontSize: 16, fill: 0xffffff });
    const random = new Random(6);
    const labels = [];
    for (let index = 0; index < count; index++) {
        const label = new PIXI.BitmapText({ text: `Label ${index}\nframe 0`, style });
        const x = Math.floor(random.between(0, SIZE[0] - 140));
        label.position.set(x, Math.floor(random.between(0, SIZE[1] - 36)));
        stage.addChild(label);
        labels.push(label);
    }
    return (step) => {
        if (!changes) return;
        for (const [index, label] of labels.entries()) {
            label.text = `Label ${index}\nframe ${numberOf(step, index, count)}`;
        }
    };
}

/** What loading the font would do. The page has a character for each pixel. */
function addFont(PIXI, { font, page }) {
    const read = (file) => new TextDecoder().decode(file);
    const rows = read(page).trim().split('\n');
    const pixels = Array.from(rows.join(''), (pixel) => Array(4).fill(pixel === '#' ? 255 : 0));
    const source = sourceOf(PIXI, new Uint8Array(pixels.flat()), rows[0].length, rows.length);
    const data = PIXI.bitmapFontTextParser.parse(read(font));
    const textures = [new PIXI.Texture({ source })];
    PIXI.Cache.set(`${data.fontFamily}-bitmap`, new PIXI.BitmapFont({ data, textures }));
}
