// What the system says about the programs that use the GPU has to be understood, or nobody would notice them.

import assert from 'node:assert/strict';
import { test } from 'node:test';

import { webDirectory } from '../../driver/build.mjs';
import { Chrome } from '../../driver/chrome.mjs';
import { Watcher } from '../../driver/conditions.mjs';
import { serve } from '../../driver/server.mjs';

/** Keeps the GPU busy, with pauses, until the page is closed. */
function draw() {
    const gl = Object.assign(document.createElement('canvas'), { width: 1024, height: 1024 }).getContext('webgl2');
    const program = gl.createProgram();
    const vertex = `#version 300 es
        void main() { gl_Position = vec4(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0, 0.0, 1.0); }`;
    const fragment = `#version 300 es
        precision highp float;
        out vec4 color;
        void main() { float x = gl_FragCoord.x; for (int i = 0; i < 200; i++) x = sin(x + gl_FragCoord.y); color = vec4(x); }`;
    for (const [type, source] of [[gl.VERTEX_SHADER, vertex], [gl.FRAGMENT_SHADER, fragment]]) {
        const shader = gl.createShader(type);
        gl.shaderSource(shader, source);
        gl.compileShader(shader);
        gl.attachShader(program, shader);
    }
    gl.linkProgram(program);
    gl.useProgram(program);
    setInterval(() => {
        gl.drawArrays(gl.TRIANGLES, 0, 3);
        gl.flush();
    }, 5);
    return gl.getProgramParameter(program, gl.LINK_STATUS);
}

test('what other programs use of the GPU is seen, without our own', { skip: process.platform !== 'darwin' }, async () => {
    const server = await serve(webDirectory(true));
    const chrome = await Chrome.launch({ headless: true });
    // To the first one, this Chrome is one of the others. Programs of the user are others to both.
    const [stranger, own] = [new Watcher({ own: 'none' }), new Watcher()];
    try {
        const page = await chrome.openPage();
        await page.open(`${server.url}/page/size.js`);
        assert.ok(await page.evaluate(`(${draw})()`));
        const start = Date.now();
        const [all, others] = await Promise.all([stranger.usual(4), own.usual(4)]);
        const used = all.gpu.total - others.gpu.total;
        assert.ok(used > 5 && used < 110, `this page used ${used.toFixed(1)} % of the GPU`);
        assert.ok(all.gpu.programs.some(({ command }) => command.startsWith('Google Chrome')));
        const seen = await stranger.since(start);
        assert.ok(seen.gpu.most >= seen.gpu.mean && seen.gpu.mean > 5, JSON.stringify(seen));
    } finally {
        stranger.close();
        own.close();
        await chrome.close();
        await server.close();
    }
});
