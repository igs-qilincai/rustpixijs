// Puts modules of the page into a single classic script, which can run before anything else in a page that is not ours.

import { readFile } from 'node:fs/promises';
import { posix } from 'node:path';

import { HERE } from './paths.mjs';

const IMPORT = /^import \{([^}]*)\} from '([^']+)';$/gm;
const EXPORT = /^export ((?:async )?function|class|const) (\w+)/gm;

/**
 * Only knows what the modules of the page use: imports of names from files next to them, and exports in front of what they
 * name.
 *
 * @param entry - such as `demo.js`
 * @param read - resolves to the text of a module
 * @returns an expression for the exports of the entry
 */
export async function bundle(entry, read = (name) => readFile(`${HERE}/page/${name}`, 'utf8')) {
    const parts = [];
    const seen = new Set();
    const add = async (name) => {
        if (seen.has(name)) return;
        seen.add(name);
        const text = await read(name);
        for (const [, , path] of text.matchAll(IMPORT)) await add(posix.normalize(path));
        const names = [...text.matchAll(EXPORT)].map(([, , exported]) => exported);
        const code = text
            .replace(IMPORT, (_, list, path) => `const {${list}} = modules['${posix.normalize(path)}'];`)
            .replace(EXPORT, '$1 $2');
        if (/^(import|export)\b/m.test(code)) throw new Error(`${name} has an import or export that is not understood`);
        parts.push(`modules['${name}'] = (() => {\n${code}\nreturn { ${names.join(', ')} };\n})();`);
    };
    await add(entry);
    return `(() => {\nconst modules = {};\n${parts.join('\n')}\nreturn modules['${entry}'];\n})()`;
}
