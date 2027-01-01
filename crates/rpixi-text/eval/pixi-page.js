// Runs in Chrome. Sets `evaluation` to a promise for what pixi.mjs writes.
import * as PIXI from './pixi.mjs';

const { CanvasTextGenerator, CanvasTextMetrics, TextStyle } = PIXI;
const SANS = 'Rpixi Test Sans';
const TC = 'Rpixi Test TC';
const VARIABLE = 'Rpixi Test Variable';
// Their letters also depend on the font size: one has the smallest size by default, the other one in between.
const SIZED = 'Rpixi Test Sized';
const OPTICAL = 'Rpixi Test Optical';
const HEBREW = 'Rpixi Test Hebrew';
const EMOJI = 'Rpixi Test Emoji';
const FILES = {
    [SANS]: 'RpixiTestSans.ttf', [TC]: 'RpixiTestTC.otf', [VARIABLE]: 'RpixiTestVariable.ttf', [SIZED]: 'RpixiTestSized.ttf',
    [OPTICAL]: 'RpixiTestOptical.ttf', [HEBREW]: 'RpixiTestHebrew.ttf', [EMOJI]: 'RpixiTestEmoji.ttf',
};
const HAS_WEIGHTS = [VARIABLE, SIZED, OPTICAL];

const parameters = new URLSearchParams(location.search);
const count = Number(parameters.get('count'));
const kinds = (parameters.get('kinds') ?? '').split(',');
const has = (kind) => kinds.includes(kind);
let state = Number(parameters.get('seed'));

/** Mulberry32. */
function random() {
    state = (state + 0x6D2B79F5) | 0;
    let t = Math.imul(state ^ (state >>> 15), 1 | state);

    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;

    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}

const pick = (list) => list[Math.floor(random() * list.length)];
const chance = (probability) => random() < probability;
const round = (value) => Math.round(value * 1000) / 1000;
const times = (number, make) => Array.from({ length: number }, (_, index) => make(index));

const WORDS = ['AVATAR', 'To', 'Wave', 'Ty,', 'yo', 'fjord', 'office', 'quick', 'brown', 'The', 'lazy', 'dog.', '100',
    'Lv.99', 'x', 'état', 'Ångström', 'mm', '(a)', 'supercalifragilistic', 'mm-nn', 'state-of-the-art', 'nn–mm',
    'T-shirt', 'x/A', '–Ty', '+/V',
    '繁體中文', '金幣', '測試，開始', '獲得100枚',
    '😀', '👍🏽', '👨‍👩‍👧', '🇹🇼', 'a😀b', '❤️',
    'e\u{301}tat', 'A\u{30A}', 'n\u{303}n\u{303}', 'o\u{302}\u{301}',
    'שלום', 'עולם,', '(אב)', 'ab שלום cd',
    '\u{A0}x', 'a\u{2003}b', '\u{3000}', 'a\u{200B}b', 'so\u{AD}ft', 'x\u{2009}y'];
const SPACES = [' ', ' ', ' ', ' ', ' ', '  ', '   ', '\n', '\n', '\n\n', '\t', '\r\n', ' \n ', ''];

function randomText(words, spaces = SPACES) {
    return times(1 + Math.floor(random() * words), () => pick(WORDS) + pick(spaces)).join('') + (chance(0.5) ? 'end' : '');
}

/** Puts some of the words into tags. */
function randomTags(words, tags) {
    const open = [];
    let text = '';

    for (let i = 0; i < words; i++) {
        if (chance(0.4)) {
            open.push(pick(tags));
            text += has('tags') && chance(0.2) ? `< ${open.at(-1)} >` : `<${open.at(-1)}>`;
        }
        text += pick(WORDS) + (chance(0.8) ? pick(SPACES) : '');
        if (open.length && chance(0.5)) text += `</${open.pop()}>`;
        if (has('tags') && chance(0.15)) text += pick(['<c>', '</c>', '</a>', '</b>', '<', '>', '<>', '</', '<a', '</ a >', '<a><b>', '<A>', '<a/>']);
    }
    while (open.length && !(has('tags') && chance(0.3))) text += `</${open.pop()}>`;

    return text;
}

/** Together, the fonts have every character. Chrome would take others from the system. */
function randomFont() {
    const families = pick([
        [SANS, TC, HEBREW], [SANS, TC, HEBREW], [SANS, TC, HEBREW], [VARIABLE, TC, SANS, HEBREW],
        [SIZED, TC, SANS, HEBREW], [OPTICAL, TC, SANS, HEBREW], [HEBREW, pick([SIZED, OPTICAL]), TC, SANS],
    ]);
    const style = {
        fontFamily: [...families, EMOJI],
        fontSize: has('sizes') && chance(0.2) ? pick([1, 3, 7.3, 150, 400, 0.5]) : pick([9, 12, 16, 17.3, 20, 26, 33.5, 48]),
    };

    if (families.some((family) => HAS_WEIGHTS.includes(family)) || chance(0.2)) style.fontWeight = pick(['400', '550', '700', '900']);
    if (chance(0.1)) style.fontVariant = 'small-caps';
    if (chance(0.1)) style.fontStyle = 'italic';

    return style;
}

const randomStroke = () => ({ width: pick([1, 2, 7]), color: 'red' });

function randomGradient() {
    const point = () => ({ x: pick([0, 0, 0.5, 1]), y: pick([0, 0.25, 1]) });
    const radial = chance(0.3);

    return {
        type: radial ? 'radial' : 'linear',
        textureSpace: pick(['local', 'local', 'global']),
        colorStops: times(pick([2, 3]), (index) => ({ offset: pick([0, 0.5, 1, index / 2]), color: '#ff8000' })),
        ...(radial
            ? { center: point(), innerRadius: 0.1, outerCenter: point(), outerRadius: 0.5 }
            : pick([{ start: { x: 0, y: 0 }, end: { x: 0, y: 1 } }, { start: point(), end: point() }])),
    };
}

/** Options for the constructor of TextStyle. Gradients are still descriptions. */
function randomStyle(tagged) {
    const style = randomFont();
    const set = (probability, name, value) => {
        if (chance(probability)) style[name] = value();
    };

    set(0.4, 'letterSpacing', () => pick(has('spacing') ? [1, 5, -1, 2.5, -4, 0.1, 40] : [1, 5, -1, 2.5]));
    if (has('baseline')) set(0.3, 'textBaseline', () => pick(['top', 'hanging', 'middle', 'ideographic', 'bottom']));
    if (chance(0.1)) style.whiteSpace = pick(['normal', 'pre-line']);
    set(0.3, 'lineHeight', () => pick([10, 30, 52]));
    set(0.3, 'leading', () => pick([5, -3]));
    set(0.3, 'stroke', randomStroke);
    set(0.2, 'dropShadow', () => ({ distance: pick([0, 4, 10]), angle: pick([0, 0.5, 2]), blur: 0, alpha: 1, color: 'blue' }));
    set(0.3, 'padding', () => pick([3, 10]));
    set(0.8, 'align', () => pick(['center', 'right', 'justify']));
    if (chance(0.65)) {
        style.wordWrap = true;
        style.wordWrapWidth = has('narrow') && chance(0.25) ? pick([0, 1, 5, 12]) : 30 + Math.floor(random() * 400);
        style.breakWords = chance(0.4);
        style.whiteSpace = pick(['pre', 'pre', 'normal', 'pre-line']);
    }
    if (tagged) {
        style.tagStyles = Object.fromEntries(['a', 'b'].map((name) => {
            const tag = chance(0.7) ? { fontSize: pick([10, 24, 60]) } : {};

            if (chance(0.3)) tag.letterSpacing = pick([0, 4]);
            if (chance(0.3)) tag.stroke = { width: pick([1, 9]), color: 'green' };
            if (chance(0.2)) tag.lineHeight = pick([20, 80]);
            if (chance(0.2)) tag.fontFamily = [VARIABLE, TC, SANS, HEBREW, EMOJI];
            if (has('tags')) {
                if (chance(0.2)) tag.fontWeight = pick(['400', '700']);
                if (chance(0.15)) tag.fontStyle = 'italic';
                if (chance(0.15)) tag.fontVariant = 'small-caps';
                if (has('baseline') && chance(0.2)) tag.textBaseline = pick(['top', 'middle', 'alphabetic', 'bottom']);
                if (chance(0.2)) tag.dropShadow = { distance: pick([0, 4, 10]), angle: pick([0, 0.5, 2]), blur: 0, alpha: 1, color: 'blue' };
            }

            return [name, tag];
        }));
    }

    return style;
}

const FILLED = ['fill', 'stroke'];

/** Makes the style. Gradients in it are replaced. */
function makeStyle(options) {
    const copy = structuredClone(options);
    const replace = (style) => {
        for (const name of FILLED) {
            if (style[name]?.gradient) style[name].fill = new PIXI.FillGradient(style[name].gradient);
            if (style[name]?.gradient && name === 'fill') style[name] = style[name].fill;
            else delete style[name]?.gradient;
        }
    };

    replace(copy);
    Object.values(copy.tagStyles ?? {}).forEach(replace);

    return new TextStyle(copy);
}

function measure(text, style) {
    const m = CanvasTextMetrics.measureText(text, makeStyle(style));

    return {
        text, style,
        size: [m.width, m.height, m.maxLineWidth, m.lineHeight].map(round),
        font: [m.fontProperties.ascent, m.fontProperties.descent].map(round),
        lines: m.lines,
        widths: m.lineWidths.map(round),
        ...(m.runsByLine && {
            runs: m.runsByLine.map((runs) => runs.map((run) => run.text)),
            heights: m.lineHeights.map(round),
            ascents: m.lineAscents.map(round),
        }),
    };
}

/** Records what the generator draws: part, shadow, text, position and the gradient it is filled with. */
const calls = [];
const gradients = new WeakMap();

for (const { prototype } of [CanvasRenderingContext2D, OffscreenCanvasRenderingContext2D]) {
    for (const [name, part] of [['strokeText', 'stroke'], ['fillText', 'fill']]) {
        const original = prototype[name];

        prototype[name] = function (text, x, y) {
            const gradient = gradients.get(this[`${part}Style`]);
            const isShadow = this.shadowColor !== 'rgba(0, 0, 0, 0)';
            const call = [part, isShadow, text, round(x), round(y)];

            // The text itself is above the picture then.
            if (isShadow) call.push(round(this.shadowOffsetX), round(this.shadowOffsetY + y));
            else if (gradient) call.push(gradient);
            calls.push(call);

            return original.call(this, text, x, y);
        };
    }
    for (const name of ['createLinearGradient', 'createRadialGradient']) {
        const original = prototype[name];

        prototype[name] = function (...numbers) {
            const gradient = original.apply(this, numbers);

            gradients.set(gradient, { numbers: numbers.map(round), stops: [] });

            return gradient;
        };
    }
}
const addColorStop = CanvasGradient.prototype.addColorStop;

CanvasGradient.prototype.addColorStop = function (offset, color) {
    gradients.get(this).stops.push(round(offset));

    return addColorStop.call(this, offset, color);
};

function draw(text, style) {
    calls.length = 0;
    const { canvasAndContext } = CanvasTextGenerator.getCanvasAndContext({ text, style: makeStyle(style) });

    CanvasTextGenerator.returnCanvasAndContext(canvasAndContext);

    return { text, style, calls: [...calls] };
}

function trim(text, style) {
    const { canvasAndContext, frame } = CanvasTextGenerator.getCanvasAndContext({ text, style: makeStyle(style) });

    CanvasTextGenerator.returnCanvasAndContext(canvasAndContext);

    return { text, style, frame: [frame.x, frame.y, frame.width, frame.height] };
}

/** Whether PixiJS takes the characters of each line from the right place. It does not if spaces were left out within one. */
function findsLines(text, lines) {
    let rest = text.replaceAll(/[\r\n]/g, '');

    return lines.every((line) => {
        if (!/^\s/.test(line)) rest = rest.trimStart();
        const found = rest.startsWith(line);

        rest = rest.slice(line.length);

        return found;
    });
}

/** `null` if PixiJS loses characters or puts them on wrong lines, which happens when spaces were left out. */
function split(text, style) {
    let node;

    try {
        node = new PIXI.SplitText({ text, style: makeStyle(style) });
    } catch {
        return null;
    }
    const { lines, runsByLine } = CanvasTextMetrics.measureText(text, makeStyle(style));
    const textOf = (line) => line.children.map((word) => word.children.map((char) => char.text).join('')).join(' ');
    const words = (line) => line.split(' ').filter(Boolean).join(' ');

    if (lines.length !== node.lines.length || (!runsByLine?.length && !findsLines(text, lines))) return null;
    if (lines.map(words).join('\n') !== node.lines.map(textOf).join('\n')) return null;

    return {
        text, style,
        lines: node.lines.map((line) => [round(line.y), line.children.map((word) =>
            [round(word.x), word.children.map((char) => [char.text, round(char.x)])])]),
    };
}

/** A font that is filled by several texts, and what is laid out with it. */
function bitmap(index) {
    const style = { ...randomFont(), ...(chance(0.3) && { stroke: randomStroke() }) };
    const options = { resolution: pick([1, 1, 2]), padding: pick([4, 4, 0, 9]), skipKerning: chance(0.1) };
    const overrideSize = chance(0.7);
    const font = new PIXI.DynamicBitmapFont({ style: makeStyle(style), overrideFill: !style.stroke, overrideSize, ...options });
    const texts = times(3, () => randomText(3));

    for (const text of texts) font.ensureCharacters(text);
    const chars = Object.entries(font.chars).map(([char, data]) => {
        const frame = data.texture?.frame;
        const page = font.pages.findIndex((entry) => entry.texture.source === data.texture?.source);
        const kerning = Object.entries(data.kerning).filter(([, amount]) => Math.abs(amount) > 0.001);

        return [char, [data.xOffset, data.yOffset, data.xAdvance].map(round),
            frame ? [page, ...[frame.x, frame.y, frame.width, frame.height].map(round)] : null,
            Object.fromEntries(kerning.map(([other, amount]) => [other, round(amount)]))];
    });
    const layouts = texts.map((text) => {
        const layoutStyle = { ...randomStyle(false), fontFamily: style.fontFamily };
        const made = makeStyle(layoutStyle);
        const trimEnd = chance(0.7);
        const layout = PIXI.getBitmapTextLayout(CanvasTextMetrics.graphemeSegmenter(text), made, font, trimEnd);

        return {
            text, style: layoutStyle, trimEnd,
            size: [layout.width, layout.height, layout.scale].map(round),
            // Newlines have a position, but nothing else.
            lines: layout.lines.map((line) =>
                [round(line.width), line.chars, line.charPositions.slice(0, line.chars.length).map(round)]),
        };
    });

    return {
        style, options, overrideSize, chars, layouts,
        metrics: [font.fontMetrics.fontSize, font.lineHeight, font.baseLineOffset].map(round),
        pages: [font.pages.length, font.pages[0].canvasAndContext.canvas.width],
    };
}

/** How far the baselines are above the alphabetic one, at 100 pixels. */
function baselines(family) {
    const context = new OffscreenCanvas(1, 1).getContext('2d');

    context.font = `100px "${family}"`;
    const ascent = (name) => {
        context.textBaseline = name;

        return context.measureText('x').actualBoundingBoxAscent;
    };
    const names = ['top', 'hanging', 'middle', 'ideographic', 'bottom'];

    return { family, offsets: names.map((name) => [name, round(ascent('alphabetic') - ascent(name))]) };
}

async function evaluate() {
    for (const [family, file] of Object.entries(FILES)) {
        const data = await (await fetch(file)).arrayBuffer();

        document.fonts.add(await new FontFace(family, data, { weight: HAS_WEIGHTS.includes(family) ? '400 900' : '400' }).load());
    }

    const filled = (style) => {
        if (chance(0.5)) style.fill = { gradient: randomGradient() };
        if (style.stroke && chance(0.5)) style.stroke.gradient = randomGradient();

        return style;
    };

    return {
        version: PIXI.VERSION,
        baselines: Object.keys(FILES).map(baselines),
        measured: times(count * 3, () => measure(randomText(10), randomStyle(false))),
        tagged: times(count * 2, () => measure(randomTags(7, ['a', 'b']), randomStyle(true))),
        drawn: times(count, (index) => {
            const tagged = index % 3 === 0;
            const style = filled(randomStyle(tagged));

            if (tagged) filled(style.tagStyles.a);

            return draw(tagged ? randomTags(4, ['a', 'b']) : randomText(4), style);
        }),
        trimmed: times(count / 2, () => trim(randomText(4), { ...randomStyle(false), trim: true })),
        split: times(count, (index) => {
            const tagged = index % 3 === 0;
            const style = filled(randomStyle(tagged));

            return split(tagged ? randomTags(4, ['a', 'b']) : randomText(5), style);
        }).filter(Boolean),
        bitmap: times(count / 2, bitmap),
    };
}

globalThis.evaluation = evaluate();
