// Reads from font files which characters they have.
//
// Formats: https://www.w3.org/TR/WOFF/, https://www.w3.org/TR/WOFF2/

import { brotliDecompressSync, inflateSync } from 'node:zlib';

/** The characters a font has glyphs for, as a function on code points. */
export function coverage(font) {
    const cmap = tableOf(font, 'cmap');
    const lookups = [];
    for (let i = 0; i < cmap.readUInt16BE(2); i++) {
        const table = cmap.subarray(cmap.readUInt32BE(8 + i * 8));
        const format = table.readUInt16BE(0);
        if (format === 4) lookups.push((code) => lookUpSegments(table, code));
        else if (format === 12) lookups.push((code) => lookUpGroups(table, code));
    }
    if (lookups.length === 0) throw new Error('the font has no character map of format 4 or 12');
    return (code) => lookups.some((lookup) => lookup(code) !== 0);
}

function lookUpSegments(table, code) {
    const length = table.readUInt16BE(6);
    for (let at = 14; at < 14 + length && code <= 0xffff; at += 2) {
        if (table.readUInt16BE(at) < code) continue;
        const start = table.readUInt16BE(at + length + 2);
        if (start > code) return 0;
        const delta = table.readUInt16BE(at + 2 * length + 2);
        const offsetAt = at + 3 * length + 2;
        const offset = table.readUInt16BE(offsetAt);
        if (offset === 0) return (code + delta) & 0xffff;
        const glyph = table.readUInt16BE(offsetAt + offset + 2 * (code - start));
        return glyph && (glyph + delta) & 0xffff;
    }
    return 0;
}

function lookUpGroups(table, code) {
    for (let i = 0, at = 16; i < table.readUInt32BE(12); i++, at += 12) {
        const start = table.readUInt32BE(at);
        if (code >= start && code <= table.readUInt32BE(at + 4)) return table.readUInt32BE(at + 8) + code - start;
    }
    return 0;
}

function tableOf(font, tag) {
    const signature = font.toString('latin1', 0, 4);
    const read = { wOF2: tableOfWoff2, wOFF: tableOfWoff }[signature] ?? tableOfSfnt;
    const table = read(font, tag);
    if (!table) throw new Error(`the font has no table ${tag}`);
    return table;
}

function tableOfSfnt(font, tag) {
    for (let i = 0; i < font.readUInt16BE(4); i++) {
        const entry = font.subarray(12 + i * 16);
        if (entry.toString('latin1', 0, 4) !== tag) continue;
        return font.subarray(entry.readUInt32BE(8), entry.readUInt32BE(8) + entry.readUInt32BE(12));
    }
}

function tableOfWoff(font, tag) {
    for (let i = 0; i < font.readUInt16BE(12); i++) {
        const entry = font.subarray(44 + i * 20);
        if (entry.toString('latin1', 0, 4) !== tag) continue;
        const [offset, packed, length] = [4, 8, 12].map((at) => entry.readUInt32BE(at));
        const data = font.subarray(offset, offset + packed);
        return packed < length ? inflateSync(data) : data;
    }
}

/** The first tags in the order of the specification, which the files refer to by index. */
const KNOWN_TAGS = ['cmap', 'head', 'hhea', 'hmtx', 'maxp', 'name', 'OS/2', 'post', 'cvt ', 'fpgm', 'glyf', 'loca'];

/** All tables are packed together. Those that are stored in another form, such as `glyf`, are not decoded. */
function tableOfWoff2(font, tag) {
    let at = 48;
    const base128 = () => {
        let value = 0;
        let byte;
        do {
            byte = font[at++];
            value = value * 128 + (byte & 127);
        } while (byte & 128);
        return value;
    };
    let found;
    let start = 0;
    for (let i = 0; i < font.readUInt16BE(12); i++) {
        const flags = font[at++];
        const index = flags & 63;
        const name = index === 63 ? font.toString('latin1', at, (at += 4)) : KNOWN_TAGS[index];
        const isOutline = index === 10 || index === 11;
        const isTransformed = isOutline ? flags >> 6 === 0 : flags >> 6 !== 0;
        const length = base128();
        const stored = isTransformed ? base128() : length;
        if (name === tag && !isTransformed) found = [start, start + stored];
        start += stored;
    }
    return found && brotliDecompressSync(font.subarray(at, at + font.readUInt32BE(20))).subarray(...found);
}
