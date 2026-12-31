// What the demos get when they import 'pixi.js': the official build, with an `Application` that uses the backend
// under test and that several copies of a demo can share.

import * as PIXI from '/reference/npm/pixi.js/dist/pixi.min.mjs';

export * from '/reference/npm/pixi.js/dist/pixi.min.mjs';

const shell = globalThis.demoShell;
const { backend, copies, hasTexts } = shell.options;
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
        const isContainer = options instanceof PIXI.Container;
        const target = isContainer ? rest[0]?.renderTexture : options.target;
        if (target && target !== renderer.view.renderTarget) {
            render(options, ...rest);
            return;
        }
        shell.order.push('draw');
        shell.view.stage ??= isContainer ? options : options.container;
        // Only while it draws. The demo itself never sees that its texts are hidden.
        hiding(hasTexts ? [] : shownNodes(shell.view.stage).filter(isText), () => render(options, ...rest));
    };
    // With a foreign context, the canvas on the page is that of the context.
    shell.view = { renderer, stage, canvas: renderer.gl?.canvas ?? renderer.canvas };
}

const KINDS = { text: 'Text', bitmapText: 'BitmapText', htmlText: 'HTMLText' };
const isText = (node) => KINDS[node.renderPipeId] !== undefined;

/** The nodes that draw something themselves, in the order in which they are drawn. */
function shownNodes(root) {
    const nodes = [];
    const visit = (node) => {
        if (!node.visible || node.alpha === 0 || !node.renderable) return;
        if (node.renderPipeId) nodes.push(node);
        node.children.forEach(visit);
    };
    visit(root);
    return nodes;
}

/** Unlike `visible`, `renderable` leaves the bounds as they are, and so also what filters and caches cover. */
function hiding(nodes, draw) {
    for (const node of nodes) node.renderable = false;
    try {
        draw();
    } finally {
        for (const node of nodes) node.renderable = true;
    }
}

const MOST_NODES = 200;

/**
 * Finds out which pixels show each node, by leaving out one after the other. Texts are not among them.
 *
 * @param takePixels - returns the pixels on the canvas
 * @param findChanged - returns the pixels in which two pictures differ, as in driver/runs.mjs
 * @returns `nodes`, as `{ name, runs }`, and the names of those that change nothing
 */
export function measureNodes(takePixels, findChanged) {
    const { renderer, stage } = shell.view;
    const all = shownNodes(stage).filter((node) => !isText(node));
    const interval = Math.max(1, all.length / MOST_NODES);
    const leaves = Array.from({ length: Math.min(all.length, MOST_NODES) }, (_, i) => all[Math.floor(i * interval)]);
    const order = [...shell.order];
    // Demos may move something in `onRender`, which must not happen more often than usual.
    const { runOnRender } = PIXI.RenderGroup.prototype;
    PIXI.RenderGroup.prototype.runOnRender = () => {};
    const take = () => {
        renderer.render({ container: stage, clear: true });
        return takePixels();
    };
    const [nodes, unmeasured] = [[], []];
    /** Whether a node changed something. */
    const tried = new Map();
    try {
        const complete = take();
        for (const leaf of leaves) {
            const name = `${leaf.renderPipeId} ${all.indexOf(leaf)}`;
            // What is inside a cache only shows once that is updated, so its parents are tried as well.
            let isMeasured = false;
            for (let node = leaf; node && node !== stage && !isMeasured; node = node.parent) {
                // HTML is not on the canvas, and would lose the focus. The picture of the page shows it.
                if (node.renderPipeId === 'dom') continue;
                if (!tried.has(node)) {
                    let pixels;
                    hiding([node], () => (pixels = take()));
                    const runs = findChanged(complete, pixels);
                    tried.set(node, runs.length > 0);
                    if (runs.length > 0) nodes.push({ name: node === leaf ? name : `the parent of ${name}`, runs });
                }
                isMeasured = tried.get(node);
            }
            if (!isMeasured) unmeasured.push(name);
        }
        take();
    } finally {
        PIXI.RenderGroup.prototype.runOnRender = runOnRender;
        shell.order.splice(0, Infinity, ...order);
    }
    return { nodes, unmeasured };
}

/** What the browser made of the SVG files that sprites show, as `{ url, width, height, resolution, pixels }`. */
export function svgTextures() {
    const sources = shownNodes(shell.view.stage).map((node) => node.texture?.source);
    const svgs = new Set(sources.filter((source) => /\.svg(\?|$)/.test(source?.label)));
    return [...svgs].map(({ label: url, resource, resolution }) => {
        const { width, height } = resource;
        const { data } = resource.getContext('2d').getImageData(0, 0, width, height);
        return { url, width, height, resolution, pixels: data };
    });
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

/** The text nodes on the screen, in the order in which they are drawn. */
export function describeTexts(root) {
    const nodes = shownNodes(root).filter((node) => isText(node) && node.text !== '');
    return nodes.map((node) => {
        const kind = KINDS[node.renderPipeId];
        const { x, y, width, height } = node.getBounds(true);
        const { fontSize, fill } = node.style;
        const isPaint = typeof fill === 'object' && fill !== null && !Array.isArray(fill);
        return {
            kind,
            text: node.text,
            size: fontSize,
            lines: countLines(kind, node),
            color: isPaint ? 'gradient' : new PIXI.Color(fill).toHexa(),
            bounds: [x, y, width, height],
        };
    });
}

function countLines(kind, { text, style }) {
    if (kind === 'BitmapText') return PIXI.BitmapFontManager.getLayout(text, style).lines.length;
    if (kind === 'HTMLText') return null;
    return PIXI.CanvasTextMetrics.measureText(text, style).lines.length;
}
