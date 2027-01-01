// Runs in Chrome. Sets `evaluation` to a promise for everything web.mjs reports.
import init, { Engine } from './text_eval_web.js';

const SANS = 'Rpixi Test Sans';
const TC = 'Rpixi Test TC';
const ALL = `${SANS},${TC},Rpixi Test Emoji`;
const VARIABLE = 'Rpixi Test Variable';
const SIZED = 'Rpixi Test Sized';
const OPTICAL = 'Rpixi Test Optical';
const segmenter = new Intl.Segmenter();

const cssFamilies = (families) => families.split(',').map((name) => `"${name}"`).join(', ');

async function load(engine) {
    for (const file of Engine.font_files()) {
        const data = await (await fetch(file)).arrayBuffer();
        const family = file.replace(/\..*/, '').replace(/([a-z])([A-Z])/g, '$1 $2');

        engine.add_font(new Uint8Array(data));
        document.fonts.add(await new FontFace(family, data, { weight: /Variable|Sized|Optical/.test(file) ? '400 900' : '400' }).load());
    }
}

function context(width = 1, height = 1) {
    return new OffscreenCanvas(width, height).getContext('2d', { willReadFrequently: true });
}

const MEASURED = [
    [SANS, 'The quick brown fox jumps over the lazy dog.'],
    [SANS, 'AVATAR Toyota Wave P. LT, To Yo. V. A'],
    [SANS, 'fj'],
    // cosmic-text shapes both sides of a hyphen on their own.
    [SANS, 'Pre-Tokyo A-V Y-Y'],
    [SANS, 'well-known/unknown (a) "b" 50%'],
    [SANS, '|ÉqÅM'],
    [SANS, 'Crème brûlée, Ångström'],
    [VARIABLE, 'Variable AVATAR To. 0123456789'],
    [SIZED, 'Sized AVATAR To. 0123456789'],
    [OPTICAL, 'Optical AVATAR To. 0123456789'],
    [ALL, '繁體中文，測試「標點」。'],
    [ALL, '獲得 100 枚 Coins！VIP會員'],
    [TC, '玩家完成每日任務後，即可獲得「黃金寶箱」一個（每日限領三次）；'],
    [TC, '鷹酬鬱籲龜鑿灣臺灣龘'],
    [TC, '他說：「『你好』嗎？」（真的……）《好》、【對】'],
    [TC, 'Lv.99 AVATAR To Wave，VIP會員'],
    [TC, 'ㄅㄆㄇㄈˊˇˋ˙'],
    [ALL, 'Hi 😀🔥 👍🏽 👨‍👩‍👧 🇹🇼'],
];

/** Compares widths with measureText for the same font bytes. */
function compareWidths(engine) {
    const canvas = context();

    return MEASURED.flatMap(([family, text]) => [12, 26, 61.5].map((size) => {
        canvas.font = `${size}px ${cssFamilies(family)}`;
        const metrics = canvas.measureText(text);
        const [advance, line, ascent, descent] = engine.measure(text, family, size);
        const ink = metrics.actualBoundingBoxLeft + metrics.actualBoundingBoxRight;

        canvas.font = `${size}px ${cssFamilies(family.split(',')[0])}`;
        const font = canvas.measureText('|ÉqÅM');

        canvas.font = `${size}px ${cssFamilies(family)}`;
        // Neighbors make Chrome halve full-width punctuation, so also add up the characters.
        const separate = Array.from(text).reduce((sum, character) => sum + canvas.measureText(character).width, 0);

        return {
            text, size, advance, canvasAdvance: metrics.width, separate,
            line, canvasLine: Math.max(metrics.width, ink),
            ascent, canvasAscent: font.actualBoundingBoxAscent,
            descent, canvasDescent: font.actualBoundingBoxDescent,
        };
    }));
}

/** Text, font size, width. Chinese characters and full-width punctuation are one em wide. */
const WRAPPED = [
    ['繁體中文沒有空白所以必須逐字斷行才能排版', 20, 100],
    ['今天天氣很好，我們去公園玩。', 20, 120],
    ['他說：「你好嗎？」我回答：「很好！」', 20, 100],
    ['請前往（活動頁面）領取《新手禮包》。', 20, 80],
    ['注意！！！剩餘時間不足……請盡快完成', 20, 100],
    ['重要——請勿關閉視窗——否則進度遺失', 20, 100],
    ['獲得 100 枚 Coins！VIP會員限定', 20, 120],
    ['使用Unity與PixiJS製作的HTML5遊戲', 20, 120],
    ['價格為NT$1,234.50元，折扣30%！', 20, 100],
    ['下載rpixi-text-evaluation-long-identifier後安裝', 20, 160],
    ['Supercalifragilisticexpialidocious是很長的單字', 20, 160],
    ['a well-known state-of-the-art word', 20, 100],
    ['see https://example.com/path/to/file.html now', 20, 160],
    ['either/or and/or 24/7 support', 20, 100],
    ['開心😀😀😀😀🔥🔥家庭👨‍👩‍👧👨‍👩‍👧國旗🇹🇼🇹🇼', 20, 100],
    ['第一行\n第二行很長需要換行才放得下', 20, 120],
    ['全形　空格　測試　文字', 20, 100],
    ['共 3 個、5 個；7 個：9 個', 20, 100],
];

/**
 * Lines of a paragraph as laid out by CSS. The default `spacing` of "normal" halves some full-width
 * punctuation, "space-all" does not.
 */
function cssLines(text, families, size, width, overflowWrap, spacing) {
    const element = document.createElement('div');

    element.style.cssText = `position:absolute; width:${width}px; white-space:pre-wrap; overflow-wrap:${overflowWrap};`
        + `text-spacing-trim:${spacing};`;
    element.style.font = `${size}px/1.5 ${cssFamilies(families)}`;
    element.textContent = text;
    document.body.append(element);

    const lines = [];
    const range = document.createRange();
    let bottom = -Infinity;

    for (const { segment, index } of segmenter.segment(text)) {
        if (segment === '\n') continue;
        range.setStart(element.firstChild, index);
        range.setEnd(element.firstChild, index + segment.length);
        const rect = range.getClientRects()[0];
        const middle = rect ? (rect.top + rect.bottom) / 2 : bottom;

        // Glyphs of different fonts have different boxes, so compare centers.
        if (middle > bottom) {
            lines.push('');
            bottom = rect.bottom;
        }
        lines[lines.length - 1] += segment;
    }
    element.remove();

    return lines.map((line) => line.trimEnd());
}

/** The texts above at the widths listed there, the others at every half em. */
function* wrapCases() {
    yield* WRAPPED;
    for (const text of [...PARAGRAPHS, ...GAME_TEXTS]) {
        for (let ems = 4; ems <= 30; ems += 0.5) yield [text, 20, ems * 20];
    }
}

/** Breaks a text wherever that is allowed. */
function compareBreaks(engine) {
    return [...WRAPPED.map(([text]) => text), ...PARAGRAPHS, ...GAME_TEXTS, ...KNOWN_DIFFERENCES].map((text) => ({
        text,
        css: cssLines(text, ALL, 20, 1, 'normal', 'space-all'),
        // Like PixiJS, spaces between words that are too wide become empty lines.
        unicode: engine.wrap(text, ALL, 20, 1, false, true).filter(Boolean),
    }));
}

const KNOWN_DIFFERENCES = [
    '電話0800-123-456，DEF-20%',
    '他说：“你好。”然后离开',
    'ちょっとラーメンをたべる',
];

const GAME_TEXTS = [
    '傷害提升25%（最高5層），持續10秒',
    '等級Lv.99（MAX）的角色無法再獲得EXP',
    '首儲禮包，$99起！原價NT$1,990元',
    '限時特價：NT$99（原價NT$199），售完為止。',
    '恭喜玩家「Player_01」獲得SSR（機率0.6%）角色！',
    '活動時間：12/31（三）10:00～1/7（三）09:59',
    'HP低於30%時，ATK+50%、DEF-20%，每場戰鬥限1次。',
    '伺服器S1《龍之谷》與S2《冰原》將於03:00合併',
    '請輸入8～16個字元（A-Z、a-z、0-9）',
    '更新內容：1.修正BUG；2.新增PVP【競技場】；3.其他',
    '連續登入第7天可領取傳說寶箱×1、金幣×10,000',
    '目前進度：3/10（30%），剩餘時間02:15:30',
    '使用USB連接iPhone15【Pro】，再點選「OK」鍵',
    '每日任務（每日05:00重置）：擊敗50隻Boss',
    '獲得「經驗加倍卡（1小時）」×3！',
    '（VIP限定）「全體攻擊＋15％」，效果可疊加。',
    '運費，¥500；滿額，€20起免運。',
    '儲值「$99」、「$299」或「$999」都能拿到「100%」回饋',
    '客服信箱service（週一至週五）；電話0800-123-456',
    '第一章：序幕……「你是誰？」、「我是Alice」、「Bob！」',
];

const PARAGRAPHS = [
    '玩家完成每日任務後，即可獲得「黃金寶箱」一個（每日限領三次）；活動期間登入再送 100 枚 Premium Coins！'
        + '若遇到問題，請聯絡客服中心，或寄信至 support-center，我們將於 24 小時內回覆。',
    '「任務」（一）：擊敗３隻怪物，取得《卷軸》、【鑰匙】……然後回報！「真的嗎？」「當然——別忘了，獎勵有限。」'
        + '『限時』活動；倒數：５、４、３！',
];

function compareWraps(engine) {
    return [...wrapCases()].map(([text, size, width]) => {
        const wrap = (breakWords, unicode) => engine.wrap(text, ALL, size, width, breakWords, unicode);

        return {
            text, width: width / size,
            css: cssLines(text, ALL, size, width, 'normal', 'space-all'),
            unicode: wrap(false, true),
            cssAnywhere: cssLines(text, ALL, size, width, 'anywhere', 'space-all'),
            cssTrimmed: cssLines(text, ALL, size, width, 'normal', 'normal'),
            unicodeBreakWords: wrap(true, true),
            pixi: wrap(false, false),
            pixiBreakWords: wrap(true, false),
        };
    });
}

function onWhite(page) {
    const picture = page.getContext('2d');

    picture.globalCompositeOperation = 'destination-over';
    picture.fillStyle = 'white';
    picture.fillRect(0, 0, page.width, page.height);

    return page;
}

const DRAWN = [
    [SANS, 'Hamburg efi 123'],
    [TC, '繁體中文，「測試」'],
    [TC, '鷹酬鬱籲龜鑿灣龘'],
    [ALL, 'Lv.99 永字八法 ㄅㄆˇ'],
    [SIZED, 'Hamburg efi 123'],
    [OPTICAL, 'Hamburg efi 123'],
];

/** Compares coverage with fillText and strokeText for the same font bytes. */
function comparePixels(engine, page) {
    const [width, height, x, y] = [600, 90, 10, 66];
    const picture = page.getContext('2d');

    page.width = width * 2;
    page.height = height * DRAWN.length * 5;

    return DRAWN.flatMap(([family, text], row) => [[14, 0], [26, 0], [26, 4], [60, 0], [60, 6]].map(([size, strokeWidth], column) => {
        const canvas = context(width, height);

        canvas.font = `${size}px ${cssFamilies(family)}`;
        canvas.lineWidth = strokeWidth;
        canvas.lineJoin = 'round';
        if (strokeWidth) canvas.strokeText(text, x, y);
        else canvas.fillText(text, x, y);
        const image = canvas.getImageData(0, 0, width, height);
        const expected = image.data;
        const actual = engine.draw(text, family, size, strokeWidth, width, height, x, y);
        const top = ((row * 5) + column) * height;

        picture.putImageData(image, width, top);
        picture.putImageData(new ImageData(new Uint8ClampedArray(expected.map((_, i) => (i % 4 === 3 ? actual[i >> 2] : 0))),
            width, height), 0, top);
        let [sum, largest, inked, over, expectedSum, actualSum] = [0, 0, 0, 0, 0, 0];

        for (let i = 0; i < actual.length; i++) {
            const alpha = expected[i * 4 + 3];
            const difference = Math.abs(alpha - actual[i]);

            expectedSum += alpha;
            actualSum += actual[i];
            if (alpha || actual[i]) inked++;
            if (difference > 51) over++;
            sum += difference;
            largest = Math.max(largest, difference);
        }

        return {
            text, size, strokeWidth, inkedPixels: inked, meanDifference: sum / inked, largest,
            pixelsOver20Percent: over, coverageRatio: actualSum / expectedSum,
        };
    }));
}

/** Draws every character of the Chinese font on its own, to find damaged or clipped glyphs. */
async function compareCharacters(engine) {
    const listed = new Set(await (await fetch('characters-tc.txt')).text());
    const side = 64;
    const canvas = context(side, side);
    const results = [];

    canvas.font = `40px ${cssFamilies(TC)}`;
    for (const character of listed) {
        canvas.clearRect(0, 0, side, side);
        canvas.fillText(character, 12, 46);
        const expected = canvas.getImageData(0, 0, side, side).data;
        const actual = engine.draw(character, TC, 40, 0, side, side, 12, 46);
        let [difference, sum] = [0, 0];

        for (let i = 0; i < actual.length; i++) {
            difference += Math.abs(expected[(i * 4) + 3] - actual[i]);
            sum += expected[(i * 4) + 3];
        }
        if (sum) results.push({ character, difference: difference / sum });
    }

    return results.sort((a, b) => b.difference - a.difference);
}

function summarize({ widths, wraps, breaks, pixels, characters }) {
    const lines = ['widths against measureText (advance, line width, ascent, descent)'];

    for (const w of widths.filter((width) => width.size === 26)) {
        const pair = (a, b) => `${a.toFixed(2)}/${b.toFixed(2)}`;

        lines.push(`  ${w.text}: ${pair(w.advance, w.canvasAdvance)} ${pair(w.line, w.canvasLine)} `
            + `${pair(w.ascent, w.canvasAscent)} ${pair(w.descent, w.canvasDescent)}`
            + (Math.abs(w.advance - w.canvasAdvance) > 0.01 ? `, characters apart ${w.separate.toFixed(2)}` : ''));
    }
    const same = (a, b) => a.join('|') === b.join('|');

    lines.push('', 'line breaks against CSS');
    const all = wraps.slice(WRAPPED.length);
    const equal = all.filter((w) => same(w.unicode, w.css) && same(w.unicodeBreakWords, w.cssAnywhere));

    lines.push(`  ${equal.length} of ${all.length} cases with a series of widths are equal in both modes`);
    const [counts, contexts] = [new Map(), new Map()];

    for (const w of all) {
        // The first line that differs shows where only one side breaks.
        const at = w.unicode.findIndex((line, i) => line !== w.css[i]);

        if (at < 0) continue;
        const [short, long] = [w.unicode[at], w.css[at] ?? ''].sort((a, b) => a.length - b.length);
        const kind = `${long === w.css[at] ? 'only rpixi' : 'only CSS'} breaks "${short.slice(-2)}|${long.slice(short.length).trimStart().slice(0, 1)}"`;

        counts.set(kind, (counts.get(kind) ?? 0) + 1);
        contexts.set(kind, w.text);
    }
    lines.push(...Array.from(counts, ([kind, count]) => `    ${count} times ${kind} in ${contexts.get(kind)}`));
    lines.push(`  ${wraps.filter((w) => same(w.unicode, w.cssTrimmed)).length} of ${wraps.length} texts are equal with trimmed punctuation`);
    for (const wrap of wraps.slice(0, WRAPPED.length)) {
        lines.push(`  ${JSON.stringify(wrap.text)}, ${wrap.width} em`);
        for (const [mode, reference] of [['unicode', 'css'], ['unicodeBreakWords', 'cssAnywhere']]) {
            if (same(wrap[mode], wrap[reference])) lines.push(`    ${mode} = ${reference}: ${wrap[mode].join('|')}`);
            else lines.push(`    ${mode}: ${wrap[mode].join('|')}`, `    ${reference}: ${wrap[reference].join('|')}`);
        }
        lines.push(`    pixi: ${wrap.pixi.join('|')}`, `    pixiBreakWords: ${wrap.pixiBreakWords.join('|')}`);
    }
    lines.push('  every allowed break');
    for (const { text, css, unicode } of breaks) {
        lines.push(same(css, unicode) ? `    same: ${css.join('|')}` : `    rpixi: ${unicode.join('|')}\n    CSS:   ${css.join('|')}`);
    }
    lines.push('', 'pixels against fillText and strokeText');
    lines.push(`  ${characters.length} characters at 40 px differ by ${characters[characters.length >> 1].difference.toFixed(3)} `
        + `of their coverage in the median, the worst: ${characters.slice(0, 8).map((c) => `${c.character} ${c.difference.toFixed(3)}`).join(', ')}`);
    lines.push(...pixels.map((p) => `  ${JSON.stringify(p)}`));

    return lines.join('\n');
}

async function evaluate() {
    await init();
    const engine = new Engine();

    await load(engine);
    const page = document.createElement('canvas');
    const extra = await fetch('extra-font');
    const files = ['RpixiTestTC.otf', ...(extra.ok ? ['extra-font'] : [])];
    const fonts = await Promise.all(files.map(async (file) => new Uint8Array(await (await fetch(file)).arrayBuffer())));
    const result = {
        report: engine.report(),
        widths: compareWidths(engine),
        wraps: compareWraps(engine),
        breaks: compareBreaks(engine),
        pixels: comparePixels(engine, page),
        characters: await compareCharacters(engine),
        bench: engine.bench() + fonts.map((font) => Engine.bench_font(font)).join(''),
        picture: onWhite(page).toDataURL(),
    };

    return { ...result, summary: summarize(result) };
}

globalThis.evaluation = evaluate();
