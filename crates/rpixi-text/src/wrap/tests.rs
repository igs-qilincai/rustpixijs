// The upstream cases come from PixiJS v8.24.0: src/scene/text/__tests__/TextMetrics.test.ts.
// Widths are synthetic there and here, so line contents are asserted instead of font metrics.

use super::*;
use crate::style::WhiteSpace;

/// East Asian wide characters and emoji are 1 em, everything else is half an em.
fn measure(text: &str) -> f32 {
    text.graphemes(true)
        .map(|cluster| match cluster.chars().next() {
            Some('\u{2014}' | '\u{2026}' | '\u{1100}'..) => 1.0,
            _ => 0.5,
        })
        .sum()
}

fn options(width: f32) -> TextStyle {
    TextStyle {
        word_wrap_width: width,
        ..TextStyle::default()
    }
}

fn wrap_lines(text: &str, style: &TextStyle, mut measure: impl FnMut(&str) -> f32) -> Vec<String> {
    let mut lines = Lines::default();
    let measure = |text: &str| {
        let gaps = text.graphemes(true).count() - 1;
        f64::from(measure(text)) + gaps as f64 * f64::from(style.letter_spacing)
    };
    word_wrap(text, style, measure, &mut lines);
    let line_text = |line: &Line| lines.text[line.text.clone()].to_owned();
    lines.lines.iter().map(line_text).collect()
}

fn unicode(text: &str, width: f32) -> Vec<String> {
    let options = TextStyle {
        line_break: LineBreak::Unicode,
        ..options(width)
    };
    wrap_lines(text, &options, measure)
}

fn pixi(text: &str, width: f32, break_words: bool) -> Vec<String> {
    let options = TextStyle {
        break_words,
        ..options(width)
    };
    wrap_lines(text, &options, measure)
}

const BREAKING_SPACES: &str = "\u{9}\u{20}\u{2000}\u{2001}\u{2002}\u{2003}\u{2004}\u{2005}\u{2006}\
    \u{2008}\u{2009}\u{200A}\u{205F}\u{3000}";
const SPACES_AND_NEWLINES: &str = " Should have\u{9}space\u{2003}at the\u{2000}beginning of the \
    line.\n   And 3 more here. But after that there should be no\u{3000}more ridiculous spaces at \
    the beginning of lines. And none at the end. And all this text is just to check the wrapping \
    abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz. I \u{2665} text. 1 2 3 4 5 6 7 8 9 0 \
    1 2 3 4 5 6 7 8 9 0 1 2     ";

#[test]
fn classifies_spaces() {
    assert!(BREAKING_SPACES.chars().all(is_breaking_space));
    assert!(
        !['\u{A0}', '\u{2007}', '\u{202F}', 'A', '\n']
            .into_iter()
            .any(is_breaking_space)
    );
    assert!(is_newline('\n') && is_newline('\r') && !is_newline('A'));
}

#[test]
fn trims_the_end_only() {
    let text = "remove white spaces to the right";
    assert_eq!(trim_right(text), text);
    assert_eq!(trim_right(&format!("{text}{BREAKING_SPACES}")), text);
    assert_eq!(trim_right(" a "), " a");
    assert_eq!(trim_right(""), "");
}

#[test]
fn tokenizes_words_spaces_and_newlines() {
    let tokens = |text| tokenize(text, LineBreak::Pixi);
    assert_eq!(tokens(""), [""; 0]);
    assert_eq!(
        tokens("a  b\n\nc\r\nd\re"),
        ["a", " ", " ", "b", "\n", "\n", "c", "\r\n", "d", "\r", "e"]
    );
    assert_eq!(tokens("a\u{A0}b"), ["a\u{A0}b"]);
    assert_eq!(
        tokens("well-known -x- y"),
        ["well-", "known", " ", "-", "x-", " ", "y"]
    );
    assert_eq!(tokens("中文，English混排"), ["中文，English混排"]);
    assert_eq!(
        tokenize("中文，English混排", LineBreak::Unicode),
        ["中", "文，", "English", "混", "排"]
    );
}

/// Chrome allows the same breaks, checked by `eval/web.mjs`.
#[test]
fn unicode_rules_break_game_texts_like_css() {
    for line in [
        "傷|害|提|升|25%|（最|高|5|層），|持|續|10|秒",
        "等|級|Lv.99|（MAX）|的|角|色|無|法|再|獲|得|EXP",
        "首|儲|禮|包，|$99|起！|原|價|NT$1,990|元",
        "限|時|特|價：|NT$99|（原|價|NT$199），|售|完|為|止。",
        "恭|喜|玩|家|「Player_01」|獲|得|SSR|（機|率|0.6%）|角|色！",
        "活|動|時|間：|12/31|（三）|10:00|～|1/7|（三）|09:59",
        "伺|服|器|S1|《龍|之|谷》|與|S2|《冰|原》|將|於|03:00|合|併",
        "更|新|內|容：|1.|修|正|BUG；|2.|新|增|PVP|【競|技|場】；|3.|其|他",
        "連|續|登|入|第|7|天|可|領|取|傳|說|寶|箱|×1、|金|幣|×10,000",
        "使|用|USB|連|接|iPhone15|【Pro】，|再|點|選|「OK」|鍵",
        "（VIP|限|定）|「全|體|攻|擊|＋|15％」，|效|果|可|疊|加。",
        "運|費，|¥500；|滿|額，|€20|起|免|運。",
        "儲|值|「$99」、|「$299」|或|「$999」|都|能|拿|到|「100%」|回|饋",
        "第|一|章：|序|幕……|「你|是|誰？」、|「我|是|Alice」、|「Bob！」",
    ] {
        let tokens = tokenize(&line.replace('|', ""), LineBreak::Unicode).join("|");
        assert_eq!(tokens, line);
    }
}

#[test]
fn missed_breaks_respect_numbers_and_combining_marks() {
    let tokens = |text: &str| tokenize(text, LineBreak::Unicode).join("|");
    // LB25: signs stay with the number they belong to.
    assert_eq!(tokens("$（5）"), "$（5）");
    assert_eq!(tokens("（5）%"), "（5）%");
    assert_eq!(tokens("（1,000）%"), "（1,000）%");
    assert_eq!(tokens("a（"), "a|（");
    // LB30 still holds for narrow brackets.
    assert_eq!(tokens("f(x)"), "f(x)");
    // LB9: a combining mark acts like the letter before it.
    assert_eq!(tokens("e\u{301}（"), "e\u{301}|（");
}

#[test]
fn keeps_all_characters_when_breaking_words() {
    let text = "012345678901234567890123456789";
    let lines = pixi(text, 3.0, true);
    assert_eq!(lines.len(), 5);
    assert_eq!(lines.concat(), text);
}

#[test]
fn only_rounding_errors_may_exceed_the_width() {
    for (line_break, allowed, too_much) in [
        (LineBreak::Pixi, 0.001, 0.003),
        (LineBreak::Unicode, 0.015, 0.017),
    ] {
        let options = TextStyle {
            line_break,
            ..options(100.0)
        };
        let lines = |excess: f32| {
            let half = 50.0 + excess / 2.0;
            wrap_lines(
                "a b",
                &options,
                |token| if token == " " { 0.0 } else { half },
            )
            .len()
        };
        assert_eq!((lines(allowed), lines(too_much)), (1, 2), "{line_break:?}");
    }
}

#[test]
fn white_space_modes() {
    for break_words in [false, true] {
        let wrap = |white_space| {
            let options = TextStyle {
                break_words,
                white_space,
                ..options(10.0)
            };
            wrap_lines(SPACES_AND_NEWLINES, &options, measure)
        };

        let pre = wrap(WhiteSpace::Pre);
        assert!(pre[0].starts_with(" Should"));
        let second = pre.iter().find(|line| line.contains("And 3")).unwrap();
        assert!(second.starts_with("   And"));

        let pre_line = wrap(WhiteSpace::PreLine);
        assert!(pre_line[0].starts_with("Should"));
        assert!(pre_line.iter().any(|line| line.starts_with("And 3")));

        let normal = wrap(WhiteSpace::Normal);
        assert!(normal.iter().any(|line| line.contains("line. And 3")));

        for (lines, may_indent) in [(&pre, true), (&pre_line, false), (&normal, false)] {
            assert!(lines.iter().all(|line| trim_right(line) == line));
            assert!(may_indent || lines.iter().all(|line| !line.starts_with(' ')));
            let widest = lines.iter().map(|line| measure(line)).fold(0.0, f32::max);
            assert_eq!(widest > 10.0, !break_words);
        }
    }
}

#[test]
fn empty_text_is_one_line() {
    assert_eq!(pixi("", 10.0, false), [""]);
    assert_eq!(pixi("  ", 10.0, false), [""]);
    assert!(split_lines("").eq([""]));
    assert!(split_lines("a\r\n\rb\n").eq(["a", "", "b", ""]));
}

#[test]
fn letter_spacing_counts_between_clusters() {
    let wrap = |letter_spacing| {
        let options = TextStyle {
            letter_spacing,
            break_words: true,
            ..options(3.0)
        };
        wrap_lines("中文字距離", &options, measure)
    };
    assert_eq!(wrap(0.0), ["中文字", "距離"]);
    // Three characters need two spaces: 3 + 2 * 0.5 > 3.
    assert_eq!(wrap(0.5), ["中文", "字距", "離"]);
}

#[test]
fn rounding_errors_do_not_wrap_text_that_fits() {
    let text = "一二三四五六七八九十";
    let options = TextStyle {
        break_words: true,
        ..options(26.1 * 5.0)
    };
    // Slightly wider than 26.1, as sums of advances can be.
    let lines = wrap_lines(text, &options, |text| {
        text.chars().count() as f32 * 26.10001
    });
    assert_eq!(lines, ["一二三四五", "六七八九十"]);
}

#[test]
fn pixi_rules_do_not_break_chinese_without_break_words() {
    let text = "今天天氣很好，我們去公園玩。";
    assert_eq!(pixi(text, 6.0, false), [text]);
    // With break_words any character may start a line, even closing punctuation.
    assert_eq!(
        pixi(text, 6.0, true),
        ["今天天氣很好", "，我們去公園", "玩。"]
    );
}

#[test]
fn unicode_rules_break_between_chinese_characters() {
    let lines = unicode("繁體中文沒有空白所以必須逐字斷行才能排版", 5.0);
    assert_eq!(
        lines,
        ["繁體中文沒", "有空白所以", "必須逐字斷", "行才能排版"]
    );
}

#[test]
fn unicode_rules_keep_punctuation_off_line_edges() {
    for (text, width, expected) in [
        (
            "今天天氣很好，我們去公園玩。",
            6.0,
            &["今天天氣很", "好，我們去公", "園玩。"][..],
        ),
        (
            "他說：「你好嗎？」我回答：「很好！」",
            5.0,
            &["他說：「你", "好嗎？」我", "回答：「很", "好！」"],
        ),
        (
            "請前往（活動頁面）領取《新手禮包》。",
            4.0,
            &["請前往", "（活動頁", "面）領取", "《新手禮", "包》。"],
        ),
        (
            "注意！！！剩餘時間不足……請盡快完成",
            5.0,
            &["注意！！！", "剩餘時間不", "足……請盡", "快完成"],
        ),
        (
            "蘋果、香蕉、橘子；還有【特價】商品",
            3.0,
            &["蘋果、", "香蕉、", "橘子；", "還有", "【特", "價】商", "品"],
        ),
    ] {
        assert_eq!(unicode(text, width), expected, "{text}");
    }
}

#[test]
fn no_line_starts_or_ends_with_the_wrong_punctuation() {
    let text = "「任務」（一）：擊敗３隻怪物，取得《卷軸》、【鑰匙】……然後回報！「真的嗎？」\
        「當然——別忘了，獎勵有限。」『限時』活動；倒數：５、４、３！";
    for width in 3..20 {
        let lines = unicode(text, width as f32);
        assert_eq!(lines.concat(), text);
        for line in lines {
            assert!(!line.starts_with([
                '，', '。', '、', '；', '：', '！', '？', '」', '』', '）', '》', '】'
            ]));
            assert!(!line.ends_with(['「', '『', '（', '《', '【']), "{line}");
        }
    }
}

#[test]
fn unicode_rules_break_at_script_changes_but_not_inside_words() {
    assert_eq!(
        unicode("使用Unity與PixiJS製作的HTML5遊戲", 6.0),
        ["使用Unity與", "PixiJS製作的", "HTML5遊戲"]
    );
    assert_eq!(
        unicode("獲得 100 枚 Coins！VIP會員限定", 5.5),
        ["獲得 100 枚", "Coins！VIP", "會員限定"]
    );
    assert_eq!(
        unicode("價格為NT$1,234.50元，折扣30%！", 5.0),
        ["價格為", "NT$1,234.50", "元，折扣", "30%！"]
    );
}

#[test]
fn long_words_overflow_or_break() {
    let text = "Supercalifragilistic是很長的單字";
    assert_eq!(
        unicode(text, 4.0),
        ["Supercalifragilistic", "是很長的", "單字"]
    );
    let options = TextStyle {
        break_words: true,
        line_break: LineBreak::Unicode,
        ..options(4.0)
    };
    assert_eq!(
        wrap_lines(text, &options, measure),
        ["Supercal", "ifragili", "stic是很", "長的單字"]
    );
    // The rest of a broken word is continued upstream too.
    assert_eq!(pixi("abcdef gh", 2.0, true), ["abcd", "ef", "gh"]);
}

#[test]
fn slashes_do_not_split_addresses() {
    assert_eq!(
        unicode("見 https://example.com/path/to 說明", 5.0),
        ["見", "https://example.com/path/to", "說明"]
    );
    assert_eq!(unicode("及/或", 2.0), ["及/", "或"]);
}

#[test]
fn emoji_sequences_stay_whole() {
    let family = "👨\u{200D}👩\u{200D}👧";
    let text = format!("家庭{family}{family}國旗🇹🇼🇹🇼👍🏽");
    for line_break in [LineBreak::Pixi, LineBreak::Unicode] {
        let options = TextStyle {
            break_words: true,
            line_break,
            ..options(1.0)
        };
        let lines = wrap_lines(&text, &options, measure);
        assert_eq!(
            lines,
            ["家", "庭", family, family, "國", "旗", "🇹🇼", "🇹🇼", "👍🏽"]
        );
    }
}

#[test]
fn full_width_spaces_break_and_disappear_at_line_ends() {
    assert_eq!(
        unicode("全形　空格　測試　文字", 5.0),
        ["全形　空格", "測試　文字"]
    );
}

#[test]
fn nothing_is_lost_for_any_width() {
    let text = "玩家 完成\n每日-任務 Premium Coins！  寄信至 support-center，24 小時\r\n👨\u{200D}👩\u{200D}👧 end";
    let visible = |text: &str| -> String { text.chars().filter(|c| !c.is_whitespace()).collect() };
    for width in [0.0, 0.1, 1.0, 2.5, 7.0, f32::MAX] {
        for line_break in [LineBreak::Pixi, LineBreak::Unicode] {
            for break_words in [false, true] {
                let options = TextStyle {
                    break_words,
                    line_break,
                    ..options(width)
                };
                let lines = wrap_lines(text, &options, measure);
                assert_eq!(visible(&lines.concat()), visible(text));
            }
        }
    }
}
