// Labels with the letters of a font file. rpixi.rs has the same with rpixi.

import { Random, numberOf } from '/page/random.js';
import { SIZE } from '/page/size.js';

const FAMILY = 'Rpixi Test Sans';

export async function create({ PIXI, stage }, { count, params: { changes }, files }) {
    document.fonts.add(await new FontFace(FAMILY, files.font).load());
    const style = new PIXI.TextStyle({ fontFamily: FAMILY, fontSize: 20, fill: 0xffffff });
    const random = new Random(7);
    const labels = [];
    for (let index = 0; index < count; index++) {
        const label = new PIXI.Text({ text: `Label ${index}\nframe 0`, style });
        const x = Math.floor(random.between(0, SIZE[0] - 130));
        label.position.set(x, Math.floor(random.between(0, SIZE[1] - 56)));
        stage.addChild(label);
        labels.push(label);
    }
    return {
        change(step) {
            if (!changes) return;
            for (const [index, label] of labels.entries()) {
                label.text = `Label ${index}\nframe ${numberOf(step, index, count)}`;
            }
        },
        blocks: () =>
            labels.map(({ text, width, height }) => {
                const { lines } = PIXI.CanvasTextMetrics.measureText(text, style);
                return { text, size: style.fontSize, lines: lines.length, width, height };
            }),
    };
}
