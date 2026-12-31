// A static file server for the test pages, bound to the loopback interface.

import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { extname, join, posix } from 'node:path';

const TYPES = {
    '.html': 'text/html; charset=utf-8',
    '.js': 'text/javascript',
    '.json': 'application/json',
    '.mjs': 'text/javascript',
    '.png': 'image/png',
    '.svg': 'image/svg+xml',
    '.wasm': 'application/wasm',
};

/**
 * @param mounts - directories by URL prefix, such as `{ '/pkg/': '…' }`
 * @param hidden - URL prefix below which nothing is served
 * @param upload - called with the URL path and the body of every POST request
 */
export async function serve(mounts, hidden, upload) {
    const server = createServer(async (request, response) => {
        const path = decodeURIComponent(new URL(request.url, 'http://localhost').pathname);
        // Isolation gives pages precise timers and shared memory.
        response.setHeader('Cross-Origin-Opener-Policy', 'same-origin');
        response.setHeader('Cross-Origin-Embedder-Policy', 'require-corp');
        response.setHeader('Cache-Control', 'no-store');
        try {
            if (request.method === 'POST') {
                const chunks = [];
                for await (const chunk of request) chunks.push(chunk);
                await upload(path, Buffer.concat(chunks));
                response.writeHead(204).end();
                return;
            }
            const file = resolveFile(mounts, hidden, path);
            const body = file && (await readFile(file).catch(() => null));
            if (!body) {
                response.writeHead(404).end();
                return;
            }
            const type = TYPES[extname(file).toLowerCase()] ?? 'application/octet-stream';
            response.writeHead(200, { 'Content-Type': type }).end(body);
        } catch (error) {
            response.writeHead(500).end(String(error.message));
        }
    });
    await new Promise((resolve, reject) => {
        server.once('error', reject);
        server.listen(0, '127.0.0.1', resolve);
    });
    return {
        url: `http://127.0.0.1:${server.address().port}`,
        close: () => {
            server.closeAllConnections();
            return new Promise((resolve) => server.close(resolve));
        },
    };
}

function resolveFile(mounts, hidden, path) {
    const clean = posix.normalize(path.replaceAll('\\', '/'));
    // Lowercase, because the file system may not care about case.
    if (clean.toLowerCase().startsWith(hidden.toLowerCase())) return null;
    const prefix = Object.keys(mounts).find((prefix) => clean.startsWith(prefix));
    return prefix ? join(mounts[prefix], clean.slice(prefix.length)) : null;
}
