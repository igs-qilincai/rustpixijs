// Serves the pages and both sides on this machine only.

import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { extname, join, posix, sep } from 'node:path';

import { HERE, PIXI } from './paths.mjs';

const TYPES = {
    '.html': 'text/html; charset=utf-8',
    '.js': 'text/javascript',
    '.json': 'application/json',
    '.mjs': 'text/javascript',
    '.wasm': 'application/wasm',
};

/**
 * @param rpixi - directory with the web build of this crate
 * @returns `url`, `uploads`: what was sent last to each path below `/upload/`, and `close()`
 */
export async function serve(rpixi) {
    const mounts = { '/page/': join(HERE, 'page'), '/scenes/': join(HERE, 'scenes'), '/pixi/': PIXI, '/rpixi/': rpixi };
    const uploads = new Map();
    const server = createServer(async (request, response) => {
        const path = posix.normalize(decodeURIComponent(new URL(request.url, 'http://localhost').pathname));
        // These make performance.now() more precise, and measuring memory possible.
        response.setHeader('Cross-Origin-Opener-Policy', 'same-origin');
        response.setHeader('Cross-Origin-Embedder-Policy', 'require-corp');
        response.setHeader('Cache-Control', 'no-store');
        try {
            if (request.method === 'POST' && path.startsWith('/upload/')) {
                const chunks = [];
                for await (const chunk of request) chunks.push(chunk);
                uploads.set(path.slice('/upload/'.length), Buffer.concat(chunks));
                response.writeHead(204).end();
                return;
            }
            const mount = Object.keys(mounts).find((prefix) => path.startsWith(prefix));
            const file = mount && join(mounts[mount], path.slice(mount.length));
            if (!file?.startsWith(mounts[mount] + sep)) throw new Error('not served');
            const body = await readFile(file);
            response.setHeader('Content-Type', TYPES[extname(file)] ?? 'application/octet-stream');
            response.writeHead(200).end(body);
        } catch {
            response.writeHead(404).end();
        }
    });
    await new Promise((resolve, reject) => {
        server.once('error', reject);
        server.listen(0, '127.0.0.1', resolve);
    });
    return {
        url: `http://127.0.0.1:${server.address().port}`,
        uploads,
        close: () => {
            server.closeAllConnections();
            return new Promise((resolve) => server.close(resolve));
        },
    };
}
