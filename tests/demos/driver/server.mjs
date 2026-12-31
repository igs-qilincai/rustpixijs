// Serves the pages, the original demos and their files. The one of the visual tests cannot be used, because demos are
// TypeScript, ask for files of other hosts and seek in videos.

import { existsSync, statSync } from 'node:fs';
import { readFile } from 'node:fs/promises';
import { createServer } from 'node:http';
import { stripTypeScriptTypes } from 'node:module';
import { extname, join, posix, sep } from 'node:path';

import { toTrueType } from './fonts.mjs';
import { applyPatch } from './patches.mjs';
import { HERE, OUTPUT, REFERENCE } from './paths.mjs';

const TYPES = {
    '.css': 'text/css',
    '.gif': 'image/gif',
    '.html': 'text/html; charset=utf-8',
    '.jpeg': 'image/jpeg',
    '.jpg': 'image/jpeg',
    '.js': 'text/javascript',
    '.json': 'application/json',
    '.mjs': 'text/javascript',
    '.mp4': 'video/mp4',
    '.otf': 'font/otf',
    '.png': 'image/png',
    '.svg': 'image/svg+xml',
    '.ts': 'text/javascript',
    '.ttf': 'font/ttf',
    '.wasm': 'application/wasm',
    '.woff': 'font/ttf',
    '.woff2': 'font/ttf',
    '.xml': 'text/xml',
};

/** Where the files are that demos load from other hosts, below `reference`. The first match counts. */
const REMOTE = [
    ['pixijs.com/assets/standard/', 'pixijs-site/static/assets/standard/'],
    ['pixijs.com/assets/', 'pixijs/examples/assets/'],
    ['userland.pixijs.io/gif/examples/chew.gif', 'pixijs-site/static/assets/chew.gif'],
];
const WEBFONT = 'ajax.googleapis.com/ajax/libs/webfont/1/webfont.js';

const MOUNTS = {
    '/harness/': join(HERE, 'page'),
    '/driver/': join(HERE, 'driver'),
    '/reference/': REFERENCE,
    // The same files, with the corrections of demos.toml.
    '/patched/': REFERENCE,
};
/** Where the web build of examples/demos goes. */
export const RPIXI = join(OUTPUT, 'rpixi/pkg');
const PAGES = { '/': 'viewer.html', '/run.html': 'run.html', '/sw.js': 'sw.js' };

/** The file below `reference` that answers a request to another host, or null. */
export function remoteFile(url) {
    const path = decodeURIComponent(url.replace(/^https?:\/\//, '').replace(/[?#].*$/, ''));
    const entry = REMOTE.find(([prefix]) => path.startsWith(prefix));
    return entry ? entry[1] + path.slice(entry[0].length) : null;
}

/**
 * @param manifest - the parsed demos.toml
 * @param options.port - 0 takes any free port
 * @param options.rpixi - directory with the web build of examples/demos
 * @param options.onRemote - called with the URL and the file, or null, of every request to another host
 * @param options.onUpload - called with the path and the body of every POST request
 */
export async function serve(manifest, { port = 0, rpixi = RPIXI, onRemote, onUpload } = {}) {
    const mounts = { ...MOUNTS, '/rpixi/': rpixi };
    const styles = manifest.font.flatMap(fontFaces).join('\n');
    const answer = async (path, headers) => {
        if (path === '/fonts.css') return { type: '.css', body: styles };
        if (path === '/demos.json') return { type: '.json', body: JSON.stringify(manifest) };
        if (PAGES[path]) return load(join(HERE, 'page', PAGES[path]), headers);
        if (path.startsWith('/remote/')) {
            const url = path.slice('/remote/'.length);
            if (url.replace(/^https?:\/\//, '') === WEBFONT) {
                onRemote?.(url, 'webfont.js');
                return load(join(HERE, 'page/webfont.js'), headers);
            }
            const file = remoteFile(url);
            const found = file && isFile(join(REFERENCE, file)) ? file : null;
            onRemote?.(url, found);
            return found && load(join(REFERENCE, found), headers);
        }
        const mount = Object.keys(mounts).find((prefix) => path.startsWith(prefix));
        if (!mount) return null;
        const base = join(mounts[mount], path.slice(mount.length));
        if (!base.startsWith(mounts[mount] + sep)) return null;
        // Bundlers let imports leave out the end of the name.
        const file = ['', '.ts', '.js', '/index.ts', '/index.js'].map((end) => base + end).find(isFile);
        if (!file) return null;
        const patch = mount === '/patched/' && manifest.patch.find((patch) => join(REFERENCE, patch.file) === file);
        return load(file, headers, patch);
    };

    const server = createServer(async (request, response) => {
        const path = posix.normalize(decodeURIComponent(new URL(request.url, 'http://localhost').pathname));
        // `normalize` also shortens the two slashes in the address of another host.
        const remote = /^\/remote\/(.*)$/.exec(new URL(request.url, 'http://localhost').pathname);
        response.setHeader('Cross-Origin-Opener-Policy', 'same-origin');
        response.setHeader('Cross-Origin-Embedder-Policy', 'require-corp');
        response.setHeader('Cache-Control', 'no-store');
        try {
            if (request.method === 'POST' && onUpload) {
                const chunks = [];
                for await (const chunk of request) chunks.push(chunk);
                await onUpload(path, Buffer.concat(chunks));
                response.writeHead(204).end();
                return;
            }
            const found = await answer(remote ? `/remote/${decodeURIComponent(remote[1])}` : path, request.headers);
            if (!found) {
                response.writeHead(404).end();
                return;
            }
            response.setHeader('Content-Type', TYPES[found.type] ?? 'application/octet-stream');
            sendBody(response, Buffer.from(found.body), request.headers.range);
        } catch (error) {
            response.writeHead(500, { 'Content-Type': 'text/plain' }).end(String(error.message));
        }
    });
    await new Promise((resolve, reject) => {
        server.once('error', reject);
        server.listen(port, '127.0.0.1', resolve);
    });
    return {
        url: `http://127.0.0.1:${server.address().port}`,
        close: () => {
            server.closeAllConnections();
            return new Promise((resolve) => server.close(resolve));
        },
    };
}

function isFile(path) {
    return existsSync(path) && statSync(path).isFile();
}

/** Browsers only seek in videos when the server sends parts of them. */
function sendBody(response, body, range) {
    const [, from, to] = /^bytes=(\d+)-(\d*)$/.exec(range ?? '') ?? [];
    if (from === undefined || Number(from) >= body.length) {
        response.setHeader('Accept-Ranges', 'bytes');
        response.writeHead(200).end(body);
        return;
    }
    const end = Math.min(to ? Number(to) : Infinity, body.length - 1);
    response.setHeader('Content-Range', `bytes ${from}-${end}/${body.length}`);
    response.writeHead(206).end(body.subarray(Number(from), end + 1));
}

async function load(file, headers, patch) {
    const type = extname(file).toLowerCase();
    let body = await readFile(file);
    if (patch) body = Buffer.from(applyPatch(patch, body.toString('utf8')));
    if (/^\.woff2?$/.test(type)) return { type, body: toTrueType(body) };
    if (type === '.ts') return { type, body: compile(body.toString('utf8')) };
    if (/^\.(frag|vert|wgsl)$/.test(type) && headers['sec-fetch-dest'] === 'script') {
        return { type: '.js', body: `export default ${JSON.stringify(body.toString('utf8'))};` };
    }
    return { type, body };
}

/** Removes the types, and imports that are left without a use, since they were types as well. */
function compile(source) {
    const code = stripTypeScriptTypes(source, { mode: 'transform' });
    const imports = /^import\s+\{([^}]*)\}\s*from\s*(['"][^'"]+['"]);?/gm;
    const rest = code.replace(imports, '').replace(/\/\*[\s\S]*?\*\/|(?<![:'"])\/\/[^\n]*/g, '');
    const isUsed = (name) => new RegExp(`(?<![\\w$])${name.replaceAll('$', '\\$')}(?![\\w$])`).test(rest);
    return code.replace(imports, (_, names, from) => {
        const used = names
            .split(',')
            .map((name) => name.trim())
            .filter((name) => name && isUsed(name.split(/\s+as\s+/).at(-1)));
        return used.length > 0 ? `import { ${used.join(', ')} } from ${from};` : '';
    });
}

function fontFaces({ families, faces }) {
    return families.flatMap((family) =>
        faces.map(({ file, weight, style = 'normal', range }) => {
            const url = `/reference/${file.split('/').map(encodeURIComponent).join('/')}`;
            const unicode = range ? ` unicode-range: ${range};` : '';
            return (
                `@font-face { font-family: "${family}"; src: url("${url}"); ` +
                `font-weight: ${weight}; font-style: ${style};${unicode} }`
            );
        }),
    );
}
