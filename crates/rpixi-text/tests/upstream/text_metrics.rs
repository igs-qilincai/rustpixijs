// Ported from PixiJS v8.24.0: src/scene/text/__tests__/TextMetrics.test.ts
//
// The names of the upstream groups are above the tests. `trimRight` is private, so its cases are in
// `src/wrap/tests.rs`.

use std::cell::Cell;
use std::rc::Rc;

use rpixi_text::layout::TextLayout;
use rpixi_text::style::{BreakRules, CustomBreaks, FontStyle, LineBreak, TextStyle, WhiteSpace};
use rpixi_text::wrap::{is_breaking_space, is_newline, tokenize};

use crate::{fill, lines, measure};

const LONG_TEXT: &str = "Sed ut perspiciatis unde omnis iste natus error sit voluptatem \
    accusantium doloremque laudantium, totam rem aperiam, eaque ipsa quae ab illo \
    inventore veritatis et quasi architecto beatae vitae dicta sunt explicabo. Nemo \
    enim ipsam voluptatem quia voluptas sit aspernatur aut odit aut fugit, sed quia \
    consequuntur magni dolores eos qui ratione voluptatem sequi nesciunt. Neque porro \
    quisquam est, qui dolorem ipsum quia dolor sit amet, consectetur, adipisci velit, \
    sed quia non numquam eius modi tempora incidunt ut labore et dolore magnam aliquam \
    quaerat voluptatem. Ut enim ad minima veniam, quis nostrum exercitationem ullam \
    corporis suscipit laboriosam, nisi ut aliquid ex ea commodi consequatur? Quis \
    autem vel eum iure reprehenderit qui in ea voluptate velit esse quam nihil \
    molestiae consequatur, vel illum qui dolorem eum fugiat quo voluptas nulla \
    pariatur?";
const SPACE_NEW_LINE_TEXT: &str = " Should have\u{9}space\u{2003}at the\u{2000}beginning of the \
    line.\n   And 3 more here. But after that there should be no\u{3000}more ridiculous spaces at \
    the beginning of lines. And none at the end. And all this text is just to check the wrapping \
    abcdefghijklmnopqrstuvwxyzabcdefghijklmnopqrstuvwxyz. I \u{2665} text. 1 2 3 4 5 6 7 8 9 0 1 \
    2 3 4 5 6 7 8 9 0 1 2     ";
const BREAKING_WORD_TEXT: &str = "Pixi.js - The HTML5 Creation Engine. Create beautiful digital \
    content with the supercalifragilisticexpialidociously fastest, most flexible 2D WebGL \
    renderer.";
const BREAKING_SPACES: [char; 14] = [
    '\u{9}', '\u{20}', '\u{2000}', '\u{2001}', '\u{2002}', '\u{2003}', '\u{2004}', '\u{2005}',
    '\u{2006}', '\u{2008}', '\u{2009}', '\u{200A}', '\u{205F}', '\u{3000}',
];
const WIDTH: f32 = 200.0;

/// The font is wider than Arial, so it is smaller to get lines like those upstream.
fn default_style(break_words: bool, white_space: WhiteSpace) -> TextStyle {
    TextStyle {
        break_words,
        font_family: vec!["Rpixi Test Variable".to_owned()],
        font_size: 18.0,
        font_style: FontStyle::Italic,
        font_weight: 900,
        word_wrap: true,
        word_wrap_width: WIDTH,
        letter_spacing: 4.0,
        white_space,
        ..TextStyle::default()
    }
}

/// No line of wrapped text begins or ends with a space.
#[track_caller]
fn assert_trimmed(layout: &TextLayout) {
    for line in lines(layout) {
        assert!(!line.starts_with(' ') && !line.ends_with(' '), "{line:?}");
    }
}

/// Newlines and spaces at the start of a line that are kept by `pre`.
fn assert_spaces_kept(layout: &TextLayout) {
    let lines = lines(layout);
    let second = lines
        .iter()
        .position(|line| line.contains("And 3"))
        .unwrap();
    assert!(lines[0].starts_with(" S"));
    assert!(lines[second].starts_with("   A"));
    for (index, line) in lines.iter().enumerate() {
        assert!(index == 0 || index == second || !line.starts_with(' '));
        assert!(!line.ends_with(' '));
    }
}

/// wordWrap with and without breakWords
#[test]
fn width_should_not_be_greater_than_word_wrap_width_with_long_text() {
    for break_words in [false, true] {
        let style = TextStyle {
            // The ends of imitated italics reach out of their lines, by less than is left of these widths.
            word_wrap_width: if break_words { 204.0 } else { 242.0 },
            ..default_style(break_words, WhiteSpace::Pre)
        };
        let layout = measure(LONG_TEXT, &style);
        assert!(layout.width < style.word_wrap_width);
        assert_trimmed(&layout);
        assert!(lines(&layout).iter().all(|line| !line.contains("  ")));
    }
}

/// wordWrap with and without breakWords
#[test]
fn only_words_that_may_not_break_exceed_word_wrap_width() {
    let layout = measure(BREAKING_WORD_TEXT, &default_style(false, WhiteSpace::Pre));
    assert!(layout.width > WIDTH);
    assert_trimmed(&layout);
    let layout = measure(BREAKING_WORD_TEXT, &default_style(true, WhiteSpace::Pre));
    assert!(layout.width < WIDTH);
    assert_trimmed(&layout);
}

/// wordWrap with and without breakWords
#[test]
fn width_should_be_within_a_character_width_from_word_wrap_width() {
    let text = ". ".repeat(52) + " ";
    for break_words in [false, true] {
        let layout = measure(&text, &default_style(break_words, WhiteSpace::Pre));
        // What did not fit, which is 4 pixels wide in Arial: another dot and the space before it.
        let next = measure(" .", &default_style(break_words, WhiteSpace::Pre)).width + 4.0;
        assert!(layout.width < WIDTH);
        assert!(layout.width + next > WIDTH, "{}", layout.width);
        assert_trimmed(&layout);
    }
}

/// wordWrap with and without breakWords
#[test]
fn should_format_correct_spaces() {
    let layout = measure(SPACE_NEW_LINE_TEXT, &default_style(false, WhiteSpace::Pre));
    assert!(layout.width > WIDTH);
    assert_spaces_kept(&layout);
    let layout = measure(SPACE_NEW_LINE_TEXT, &default_style(true, WhiteSpace::Pre));
    assert!(layout.width < WIDTH);
    assert_spaces_kept(&layout);
}

/// The parameter of `measureText` is a changed style here.
#[test]
fn should_be_able_to_override_word_wrap_to_false() {
    let style = TextStyle {
        word_wrap: false,
        ..default_style(true, WhiteSpace::Pre)
    };
    assert_eq!(measure(LONG_TEXT, &style).lines.len(), 1);
}

#[test]
fn no_words_or_characters_should_lost_or_changed() {
    let text = "012345678901234567890123456789";
    let layout = measure(text, &default_style(true, WhiteSpace::Pre));
    assert!(layout.lines.len() > 1);
    assert_eq!(lines(&layout).concat(), text);
}

/// wordWrap misc. The parts must make up the word here, so they are longer instead of other letters.
#[test]
fn should_use_configuration_callback_to_split_a_token() {
    struct Pairs(Cell<usize>);

    impl BreakRules for Pairs {
        fn split_word<'a>(&self, word: &'a str) -> Option<Vec<&'a str>> {
            self.0.set(self.0.get() + 1);
            assert_eq!(word, "testword1234567890abcd!!");
            Some(
                (0..word.len())
                    .step_by(6)
                    .map(|at| &word[at..at + 6])
                    .collect(),
            )
        }
    }

    let rules = Rc::new(Pairs(Cell::new(0)));
    let style = TextStyle {
        break_rules: Some(CustomBreaks(rules.clone())),
        word_wrap_width: 150.0,
        ..default_style(true, WhiteSpace::Pre)
    };
    let layout = measure("testword1234567890abcd!!", &style);
    assert_eq!(rules.0.get(), 1);
    let lines = lines(&layout);
    assert!(
        lines.len() > 1 && lines.iter().all(|line| line.len() % 6 == 0),
        "{lines:?}"
    );
}

/// whiteSpace `normal` and `pre-line`, with and without breakWords. The two cases about the exact lines need the
/// widths of Arial, so the letters after each newline are checked instead.
#[test]
fn multiple_spaces_should_be_collapsed() {
    for break_words in [false, true] {
        for white_space in [WhiteSpace::Normal, WhiteSpace::PreLine] {
            let layout = measure(
                SPACE_NEW_LINE_TEXT,
                &default_style(break_words, white_space),
            );
            assert_eq!(layout.width < WIDTH, break_words);
            assert_trimmed(&layout);
            let lines = lines(&layout);
            assert!(lines.iter().all(|line| !line.contains("  ")));
            assert!(lines[0].starts_with('S'));
            let starts_with_and = lines.iter().any(|line| line.starts_with("And 3"));
            let keeps_newline = white_space == WhiteSpace::PreLine;
            assert_eq!(starts_with_and, keeps_newline, "{lines:?}");
            assert!(lines.iter().any(|line| line.starts_with("abcdefg")));
        }
    }
}

#[test]
fn is_newline_cases() {
    assert!(is_newline('\n'));
    assert!(is_newline('\r'));
    assert!(!is_newline('A'));
}

#[test]
fn is_breaking_space_cases() {
    assert!(BREAKING_SPACES.into_iter().all(is_breaking_space));
    assert!(
        !['\u{A0}', '\u{2007}', '\u{202F}']
            .into_iter()
            .any(is_breaking_space)
    );
    assert!(!is_breaking_space('A'));
}

#[test]
fn tokenize_cases() {
    let tokens = |text| tokenize(text, LineBreak::Pixi);
    let all = tokens(SPACE_NEW_LINE_TEXT);
    assert_eq!(all.len(), 146);
    assert!(!all.contains(&""));
    assert_eq!(all.concat(), SPACE_NEW_LINE_TEXT);
    assert!(tokens("").is_empty());
    assert_eq!(tokens("A"), ["A"]);
    assert_eq!(tokens("\n"), ["\n"]);
    assert_eq!(tokens("\r\n"), ["\r\n"]);
    let spaces: String = BREAKING_SPACES.iter().collect();
    assert_eq!(tokens(&spaces).len(), BREAKING_SPACES.len());
}

/// collapseSpaces and collapseNewlines
#[test]
fn collapse_cases() {
    let collapses = |mode: WhiteSpace| (mode.collapses_spaces(), mode.collapses_newlines());
    assert_eq!(collapses(WhiteSpace::Pre), (false, false));
    assert_eq!(collapses(WhiteSpace::Normal), (true, true));
    assert_eq!(collapses(WhiteSpace::PreLine), (true, false));
}

/// canBreakWords and canBreakChars, which are overridden with a trait here.
#[test]
fn should_prevent_breaking_for_all_numbers() {
    struct Defaults;
    impl BreakRules for Defaults {}
    assert!(Defaults.can_break_word("text", true));
    assert!(!Defaults.can_break_word("text", false));
    assert!(Defaults.can_break_between("a", "b", "ab", 0));

    struct WholeNumbers;
    impl BreakRules for WholeNumbers {
        fn can_break_word(&self, _word: &str, _break_words: bool) -> bool {
            true
        }

        fn can_break_between(&self, part: &str, next: &str, _word: &str, _index: usize) -> bool {
            let is_number = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
            !(is_number(part) && is_number(next))
        }
    }
    let text = "=======0000,1111,9999======";
    let style = TextStyle {
        font_size: 22.0,
        word_wrap_width: 301.0,
        padding: 10.0,
        fill: fill([1.0; 3]),
        ..default_style(false, WhiteSpace::PreLine)
    };
    assert_eq!(lines(&measure(text, &style)), [text]);
    let style = TextStyle {
        break_rules: Some(CustomBreaks(Rc::new(WholeNumbers))),
        ..style
    };
    assert_eq!(
        lines(&measure(text, &style)),
        ["=======0000,1111,", "9999======"]
    );
}
