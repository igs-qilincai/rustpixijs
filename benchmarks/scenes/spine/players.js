// The setup pose defines a common scale and pivot. Each character has a track and no ticker.
import { SIZE } from '../../page/size.js';

export function play(Spine, stage, skeletonData, animation, bounds, count) {
    if (!count || bounds.width <= 0 || bounds.height <= 0) throw new Error('empty Spine scene');
    const columns = Math.ceil(Math.sqrt(count * SIZE[0] / SIZE[1]));
    const cell = [SIZE[0] / columns, SIZE[1] / Math.ceil(count / columns)];
    const scale = 0.7 * Math.min(cell[0] / bounds.width, cell[1] / bounds.height);
    const players = [];
    for (let index = 0; index < count; index++) {
        const spine = new Spine({ skeletonData, autoUpdate: false });
        spine.state.setAnimation(0, animation, true);
        spine.update(index / 512);
        const x = (index % columns) + 0.5;
        const y = Math.floor(index / columns) + 0.5;
        spine.position.set(x * cell[0], y * cell[1]);
        spine.pivot.set(bounds.x + bounds.width * 0.5, bounds.y + bounds.height * 0.5);
        spine.scale.set(scale);
        stage.addChild(spine);
        players.push(spine);
    }
    return () => {
        for (const spine of players) spine.update(65 / 4096);
    };
}
