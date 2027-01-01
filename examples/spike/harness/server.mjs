// Serves the harness page and the WASM builds on localhost.
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { extname, join, normalize } from 'node:path';

import { ROOT, WEB_BUILDS } from './build.mjs';

const TYPES = {
    '.html': 'text/html',
    '.js': 'text/javascript',
    '.mjs': 'text/javascript',
    '.wasm': 'application/wasm',
};
const REFERENCE = process.env.RPIXI_REFERENCE_DIR ?? join(ROOT, 'reference');
/** Where the files with each prefix are. */
const DIRECTORIES = {
    '/builds/': WEB_BUILDS,
    '/pixi/': join(REFERENCE, 'npm/pixi.js/dist'),
    '/': join(import.meta.dirname, 'page'),
};

/** Runs `use(port)` while the server is up. */
export async function withServer(use) {
    const server = createServer(async (request, response) => {
        const path = normalize(decodeURIComponent(new URL(request.url, 'http://localhost').pathname));
        const prefix = Object.keys(DIRECTORIES).find((prefix) => path.startsWith(prefix));
        const file = join(DIRECTORIES[prefix], path.slice(prefix.length));
        try {
            const content = await readFile(file);
            response.writeHead(200, {
                'Content-Type': TYPES[extname(file)] ?? 'application/octet-stream',
                'Cache-Control': 'no-store',
                // Makes performance.now() more precise.
                'Cross-Origin-Opener-Policy': 'same-origin',
                'Cross-Origin-Embedder-Policy': 'require-corp',
            });
            response.end(content);
        } catch {
            response.writeHead(404).end();
        }
    });
    await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
    try {
        return await use(server.address().port);
    } finally {
        server.closeAllConnections();
        server.close();
    }
}
