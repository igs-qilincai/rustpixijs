// Reads what the harness has to know about font files, and unpacks WOFF and WOFF2 to plain TrueType, because rpixi
// does not read them and both sides have to use the same file.
//
// Formats: https://www.w3.org/TR/WOFF/, https://www.w3.org/TR/WOFF2/

import { brotliDecompressSync, inflateSync } from 'node:zlib';

/** The characters a TrueType or OpenType font has glyphs for, as a function on code points. */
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

/** The axes of a variable font: `{ wght: [min, default, max] }`. */
export function axes(font) {
    const fvar = tableOf(font, 'fvar', true);
    const found = {};
    if (!fvar) return found;
    const start = fvar.readUInt16BE(4);
    for (let i = 0; i < fvar.readUInt16BE(8); i++) {
        const axis = fvar.subarray(start + i * fvar.readUInt16BE(10));
        found[axis.toString('latin1', 0, 4)] = [4, 8, 12].map((at) => axis.readInt32BE(at) / 65536);
    }
    return found;
}

function tableOf(font, tag, isOptional = false) {
    for (let i = 0; i < font.readUInt16BE(4); i++) {
        const entry = font.subarray(12 + i * 16);
        if (entry.toString('latin1', 0, 4) !== tag) continue;
        return font.subarray(entry.readUInt32BE(8), entry.readUInt32BE(8) + entry.readUInt32BE(12));
    }
    if (isOptional) return null;
    throw new Error(`the font has no table ${tag}`);
}

/** Unpacks a WOFF or WOFF2 font. Others are returned as they are. */
export function toTrueType(font) {
    const signature = font.toString('latin1', 0, 4);
    if (signature === 'wOFF') return fromWoff(font);
    if (signature === 'wOF2') return fromWoff2(font);
    return font;
}

function fromWoff(font) {
    const tables = [];
    for (let i = 0; i < font.readUInt16BE(12); i++) {
        const entry = font.subarray(44 + i * 20);
        const [offset, packed, length] = [4, 8, 12].map((at) => entry.readUInt32BE(at));
        const data = font.subarray(offset, offset + packed);
        tables.push({ tag: entry.toString('latin1', 0, 4), data: packed < length ? inflateSync(data) : data });
    }
    return writeFont(font.readUInt32BE(4), tables);
}

// In the order of the specification, which the files refer to by index.
const KNOWN_TAGS =
    'cmap head hhea hmtx maxp name OS/2 post cvt  fpgm glyf loca prep CFF  VORG EBDT EBLC gasp hdmx kern LTSH PCLT ' +
    'VDMX vhea vmtx BASE GDEF GPOS GSUB EBSC JSTF MATH CBDT CBLC COLR CPAL SVG  sbix acnt avar bdat bloc bsln cvar ' +
    'fdsc feat fmtx fvar gvar hsty just lcar mort morx opbd prop trak Zapf Silf Glat Gloc Feat Sill';

function fromWoff2(font) {
    const flavor = font.readUInt32BE(4);
    if (flavor === 0x74746366) throw new Error('font collections are not supported');
    const reader = new Reader(font.subarray(48));
    const tables = [];
    for (let i = 0; i < font.readUInt16BE(12); i++) {
        const flags = reader.u8();
        const index = flags & 63;
        const tag = index === 63 ? reader.take(4).toString('latin1') : KNOWN_TAGS.substr(index * 5, 4);
        const version = flags >> 6;
        const length = reader.base128();
        const isTransformed = tag === 'glyf' || tag === 'loca' ? version === 0 : version !== 0;
        tables.push({ tag, isTransformed, length: isTransformed ? reader.base128() : length });
    }
    const packed = reader.take(font.readUInt32BE(20));
    const data = new Reader(brotliDecompressSync(packed));
    for (const table of tables) table.data = data.take(table.length);
    const glyf = tables.find((table) => table.tag === 'glyf');
    if (glyf?.isTransformed) {
        const loca = tables.find((table) => table.tag === 'loca');
        [glyf.data, loca.data] = rebuildGlyphs(new Reader(glyf.data));
    }
    if (tables.some(({ tag, isTransformed }) => isTransformed && tag !== 'glyf' && tag !== 'loca')) {
        throw new Error('the font has a table with an unknown transform');
    }
    return writeFont(flavor, tables);
}

class Reader {
    #data;
    #at = 0;

    constructor(data) {
        this.#data = data;
    }

    take(length) {
        this.#at += length;
        if (this.#at > this.#data.length) throw new Error('the font ends too early');
        return this.#data.subarray(this.#at - length, this.#at);
    }

    u8() {
        return this.take(1)[0];
    }

    u16() {
        return this.take(2).readUInt16BE();
    }

    i16() {
        return this.take(2).readInt16BE();
    }

    u32() {
        return this.take(4).readUInt32BE();
    }

    base128() {
        let value = 0;
        for (let byte = 0x80; byte & 0x80; ) {
            byte = this.u8();
            value = value * 128 + (byte & 0x7f);
        }
        return value;
    }

    /** 255UInt16 */
    short() {
        const code = this.u8();
        if (code === 253) return this.u16();
        if (code === 255) return this.u8() + 253;
        if (code === 254) return this.u8() + 506;
        return code;
    }
}

function rebuildGlyphs(reader) {
    reader.u16();
    const options = reader.u16();
    const count = reader.u16();
    const hasLongOffsets = reader.u16() === 1;
    const sizes = Array.from({ length: 7 }, () => reader.u32());
    const [contours, points, flags, glyphs, composites, boxes, instructions] = sizes.map(
        (size) => new Reader(reader.take(size)),
    );
    const overlaps = options & 1 ? reader.take((count + 7) >> 3) : null;
    const hasBox = boxes.take(((count + 31) >> 5) << 2);
    const isSet = (bits, i) => (bits[i >> 3] & (0x80 >> (i & 7))) !== 0;

    const parts = [];
    const offsets = [0];
    let length = 0;
    for (let i = 0; i < count; i++) {
        const contourCount = contours.i16();
        const box = isSet(hasBox, i) ? boxes.take(8) : null;
        let glyph = Buffer.alloc(0);
        if (contourCount > 0) {
            const overlap = overlaps && isSet(overlaps, i) ? 0x40 : 0;
            glyph = simpleGlyph({ contourCount, box, points, flags, glyphs, instructions, overlap });
        } else if (contourCount < 0) {
            if (!box) throw new Error('a composite glyph has no bounding box');
            glyph = compositeGlyph({ box, composites, glyphs, instructions });
        }
        const padding = Buffer.alloc(-glyph.length & 3);
        parts.push(glyph, padding);
        length += glyph.length + padding.length;
        offsets.push(length);
    }
    const loca = Buffer.alloc(offsets.length * (hasLongOffsets ? 4 : 2));
    offsets.forEach((offset, i) => {
        if (hasLongOffsets) loca.writeUInt32BE(offset, i * 4);
        else loca.writeUInt16BE(offset / 2, i * 2);
    });
    return [Buffer.concat(parts), loca];
}

function simpleGlyph({ contourCount, box, points, flags, glyphs, instructions, overlap }) {
    const ends = [];
    for (let i = 0, total = 0; i < contourCount; i++) {
        total += points.short();
        ends.push(total - 1);
    }
    const steps = [];
    for (let i = 0; i <= ends.at(-1); i++) steps.push(readPoint(flags.u8(), glyphs));
    const code = instructions.take(glyphs.short());

    const bounds = box ? Buffer.from(box) : Buffer.alloc(8);
    if (!box) {
        const position = [0, 0];
        const [min, max] = [
            [Infinity, Infinity],
            [-Infinity, -Infinity],
        ];
        for (const { delta } of steps) {
            for (const axis of [0, 1]) {
                position[axis] += delta[axis];
                min[axis] = Math.min(min[axis], position[axis]);
                max[axis] = Math.max(max[axis], position[axis]);
            }
        }
        [...min, ...max].forEach((value, i) => bounds.writeInt16BE(value, i * 2));
    }

    // The coordinates are written in full. Fonts may leave out what does not change, but do not have to.
    const outline = steps.map(({ isOnCurve }, i) => (isOnCurve ? 1 : 0) | (i === 0 ? overlap : 0));
    const words = (values) => {
        const buffer = Buffer.alloc(values.length * 2);
        values.forEach((value, i) => buffer.writeUInt16BE(value & 0xffff, i * 2));
        return buffer;
    };
    return Buffer.concat([
        words([contourCount]),
        bounds,
        words([...ends, code.length]),
        code,
        Buffer.from(outline),
        words(steps.map(({ delta }) => delta[0])),
        words(steps.map(({ delta }) => delta[1])),
    ]);
}

/** Decodes the "triplet encoding" of the specification. */
function readPoint(flag, data) {
    const code = flag & 0x7f;
    const sign = (bit) => (code & bit ? 1 : -1);
    let delta;
    if (code < 10) {
        delta = [0, sign(1) * (((code & 14) << 7) + data.u8())];
    } else if (code < 20) {
        delta = [sign(1) * ((((code - 10) & 14) << 7) + data.u8()), 0];
    } else if (code < 84) {
        const byte = data.u8();
        const high = code - 20;
        delta = [sign(1) * (1 + (high & 0x30) + (byte >> 4)), sign(2) * (1 + ((high & 0x0c) << 2) + (byte & 15))];
    } else if (code < 120) {
        const high = code - 84;
        const x = 1 + (Math.floor(high / 12) << 8) + data.u8();
        delta = [sign(1) * x, sign(2) * (1 + (((high % 12) >> 2) << 8) + data.u8())];
    } else if (code < 124) {
        const [first, second, third] = data.take(3);
        delta = [sign(1) * ((first << 4) + (second >> 4)), sign(2) * (((second & 15) << 8) + third)];
    } else {
        const x = data.u16();
        delta = [sign(1) * x, sign(2) * data.u16()];
    }
    return { delta, isOnCurve: (flag & 0x80) === 0 };
}

function compositeGlyph({ box, composites, glyphs, instructions }) {
    const parts = [Buffer.from([0xff, 0xff]), box];
    let flags;
    let hasInstructions = false;
    do {
        const head = composites.take(4);
        flags = head.readUInt16BE();
        const scale = flags & 0x80 ? 8 : flags & 0x40 ? 4 : flags & 8 ? 2 : 0;
        parts.push(head, composites.take((flags & 1 ? 4 : 2) + scale));
        hasInstructions ||= (flags & 0x100) !== 0;
    } while (flags & 0x20);
    if (hasInstructions) {
        const code = instructions.take(glyphs.short());
        const length = Buffer.alloc(2);
        length.writeUInt16BE(code.length);
        parts.push(length, code);
    }
    return Buffer.concat(parts);
}

function writeFont(flavor, tables) {
    tables.sort((a, b) => (a.tag < b.tag ? -1 : 1));
    const count = tables.length;
    const power = Math.floor(Math.log2(count));
    const header = Buffer.alloc(12 + count * 16);
    header.writeUInt32BE(flavor);
    [count, 16 << power, power, count * 16 - (16 << power)].forEach((v, i) => header.writeUInt16BE(v, 4 + i * 2));
    const parts = [header];
    let offset = header.length;
    let sum = 0;
    let head;
    tables.forEach(({ tag, data }, i) => {
        const padded = Buffer.concat([data, Buffer.alloc(-data.length & 3)]);
        if (tag === 'head') {
            head = padded;
            head.writeUInt32BE(0, 8);
        }
        const at = 12 + i * 16;
        const checksum = checksumOf(padded);
        header.write(tag, at, 'latin1');
        [checksum, offset, data.length].forEach((value, j) => header.writeUInt32BE(value, at + 4 + j * 4));
        parts.push(padded);
        offset += padded.length;
        sum = (sum + checksum) >>> 0;
    });
    sum = (sum + checksumOf(header)) >>> 0;
    head?.writeUInt32BE((0xb1b0afba - sum) >>> 0, 8);
    return Buffer.concat(parts);
}

function checksumOf(data) {
    let sum = 0;
    for (let i = 0; i < data.length; i += 4) sum = (sum + data.readUInt32BE(i)) >>> 0;
    return sum;
}
