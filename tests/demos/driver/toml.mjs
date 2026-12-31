// Reads the part of TOML that demos.toml uses: tables, arrays of tables, and values that are strings, numbers,
// booleans, arrays and inline tables. Everything else is an error. The Rust side reads the same file with a real parser.

const BARE_KEY = /[A-Za-z0-9_-]+/y;
const NUMBER = /[+-]?\d+(?:\.\d+)?/y;

export function parseToml(text) {
    const root = {};
    let table = root;
    let at = 0;

    const fail = (message) => {
        throw new Error(`line ${text.slice(0, at).split('\n').length}: ${message}`);
    };
    const skip = (pattern) => {
        pattern.lastIndex = at;
        at += pattern.exec(text)[0].length;
    };
    /** Blanks, and with `lines` also line ends and comments. */
    const space = (lines) => skip(lines ? /(?:[ \t\r\n]|#[^\n]*)*/y : /[ \t]*/y);
    const expect = (token) => {
        if (!text.startsWith(token, at)) fail(`expected ${token}`);
        at += token.length;
    };
    const match = (pattern) => {
        pattern.lastIndex = at;
        const found = pattern.exec(text);
        if (found) at += found[0].length;
        return found?.[0];
    };
    const key = () => match(BARE_KEY) ?? fail('expected a key');
    const put = (target, name, item) => {
        if (Object.hasOwn(target, name)) fail(`${name} is there twice`);
        target[name] = item;
    };

    const string = () => {
        const quote = text[at];
        if (text.startsWith(quote.repeat(3), at)) fail('strings of several lines are not supported');
        const found = match(quote === '"' ? /"(?:[^"\\\n]|\\["\\nt]|\\u[0-9a-fA-F]{4})*"/y : /'[^'\n]*'/y);
        if (!found) fail('invalid string');
        return quote === '"' ? JSON.parse(found) : found.slice(1, -1);
    };
    const list = (close, item) => {
        at++;
        for (space(true); text[at] !== close; space(true)) {
            item();
            space(true);
            if (text[at] !== close) expect(',');
        }
        at++;
    };
    const value = () => {
        const start = text[at];
        if (start === '"' || start === "'") return string();
        if (start === '[') {
            const items = [];
            list(']', () => items.push(value()));
            return items;
        }
        if (start === '{') {
            const items = {};
            list('}', () => pair(items));
            return items;
        }
        const word = match(/true|false/y);
        if (word) return word === 'true';
        return Number(match(NUMBER) ?? fail('expected a value'));
    };
    const pair = (target) => {
        const name = key();
        space(false);
        expect('=');
        space(false);
        put(target, name, value());
    };

    for (space(true); at < text.length; space(true)) {
        if (text.startsWith('[[', at)) {
            at += 2;
            const name = key();
            expect(']]');
            table = {};
            (root[name] ??= []).push(table);
        } else if (text[at] === '[') {
            at++;
            const name = key();
            expect(']');
            table = {};
            put(root, name, table);
        } else {
            pair(table);
        }
        space(false);
        if (at < text.length && !/[\r\n#]/.test(text[at])) fail('expected the end of the line');
    }
    return root;
}
