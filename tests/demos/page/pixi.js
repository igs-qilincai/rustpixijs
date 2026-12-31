// What the demos get when they import 'pixi.js': the official build, with an `Application` that uses the backend
// under test and that several copies of a demo can share.

import * as PIXI from '/reference/npm/pixi.js/dist/pixi.min.mjs';

export * from '/reference/npm/pixi.js/dist/pixi.min.mjs';

const shell = globalThis.demoShell;
const { backend, copies } = shell.options;
const columns = Math.sqrt(copies);

/** The renderer that draws to the page, and what it draws. */
shell.view = null;

// Only the main thread shows when a file has arrived.
PIXI.Assets.setPreferences({ preferWorkers: false });

function adopt(renderer, stage) {
    const { name, type } = renderer;
    const expected = { webgpu: PIXI.RendererType.WEBGPU, webgl2: PIXI.RendererType.WEBGL }[backend];
    if (type !== expected) throw new Error(`the renderer uses ${name}, not ${backend}`);
    if (renderer.gl && !(renderer.gl instanceof WebGL2RenderingContext)) throw new Error('this is not WebGL 2');
    const render = renderer.render.bind(renderer);
    renderer.render = (options, ...rest) => {
        const target = options instanceof PIXI.Container ? rest[0]?.renderTexture : options.target;
        if (!target || target === renderer.view.renderTarget) shell.order.push('draw');
        render(options, ...rest);
    };
    // With a foreign context, the canvas on the page is that of the context.
    shell.view = { renderer, stage, canvas: renderer.gl?.canvas ?? renderer.canvas };
}

export class Application extends PIXI.Application {
    async init(options = {}) {
        if (!shell.view) {
            await super.init({ ...options, preference: backend === 'webgl2' ? 'webgl' : backend });
            adopt(this.renderer, this.stage);
            if (copies > 1) shell.view.stage = new PIXI.Container();
        } else {
            if (copies === 1) throw new Error('the demo creates a second application');
            this.renderer = shell.view.renderer;
            for (const plugin of PIXI.Application._plugins) plugin.init.call(this, options);
        }
        if (copies > 1) {
            // The transform sits outside the stage, which demos may change themselves.
            const index = shell.view.stage.children.length;
            const cell = new PIXI.Container({ scale: 1 / columns });
            const { width, height } = this.renderer.screen;
            cell.position.set(((index % columns) * width) / columns, (Math.floor(index / columns) * height) / columns);
            cell.addChild(this.stage);
            shell.view.stage.addChild(cell);
        }
    }

    render() {
        // All copies appear in one frame, which the page draws after they have been updated.
        if (copies > 1) shell.isDirty = true;
        else super.render();
    }
}

/** For demos that manage the renderer and the frames themselves. */
export class WebGLRenderer extends PIXI.WebGLRenderer {
    async init(options) {
        await super.init(options);
        adopt(this, null);
    }
}

const KINDS = { text: 'Text', bitmapText: 'BitmapText', htmlText: 'HTMLText' };

/** The text nodes on the screen, in the order in which they are drawn. */
export function describeTexts(root) {
    const texts = [];
    const visit = (node) => {
        if (!node.visible || node.alpha === 0 || !node.renderable) return;
        const kind = KINDS[node.renderPipeId];
        if (kind && node.text !== '') {
            const { x, y, width, height } = node.getBounds(true);
            const { fontSize, fill } = node.style;
            const isPaint = typeof fill === 'object' && fill !== null && !Array.isArray(fill);
            texts.push({
                kind,
                text: node.text,
                size: fontSize,
                lines: countLines(kind, node),
                color: isPaint ? 'gradient' : new PIXI.Color(fill).toHexa(),
                bounds: [x, y, width, height],
            });
        }
        node.children.forEach(visit);
    };
    visit(root);
    return texts;
}

function countLines(kind, { text, style }) {
    if (kind === 'BitmapText') return PIXI.BitmapFontManager.getLayout(text, style).lines.length;
    if (kind === 'HTMLText') return null;
    return PIXI.CanvasTextMetrics.measureText(text, style).lines.length;
}
