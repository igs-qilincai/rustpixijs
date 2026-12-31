// Ported from PixiJS v8.24.0: src/scene/text/canvas/utils/textTokenization.ts and wordWrap.ts
//! Greedy line wrapping. Independent of fonts: widths come from a callback.

use std::collections::HashMap;

use unicode_linebreak::{BreakClass, break_property};
use unicode_segmentation::UnicodeSegmentation;

use crate::style::{LineBreak, WhiteSpace};

pub fn is_newline(c: char) -> bool {
    matches!(c, '\n' | '\r')
}

/// Whitespace a line can break at. Excludes no-break spaces.
pub fn is_breaking_space(c: char) -> bool {
    matches!(
        c,
        '\t' | ' '
            | '\u{2000}'..='\u{2006}'
            | '\u{2008}'..='\u{200A}'
            | '\u{205F}'
            | '\u{3000}'
    )
}

/// Characters that stay on the line and allow a break after them.
fn is_break_after(c: char) -> bool {
    matches!(c, '-' | '\u{2010}' | '\u{2013}' | '\u{2014}' | '\u{00AD}')
}

/// Breaks between `before` and `after` that UAX #14 allows but `unicode-linebreak` misses. It
/// implements neither the exception of LB30 for full-width brackets nor the condition of LB25 that the
/// sign belongs to a number.
fn is_missed_break(before: &str, after: &str) -> bool {
    let class = |c: char| break_property(c.into());
    let attached = |c: &char| {
        let class = class(*c);
        matches!(
            class,
            BreakClass::CombiningMark | BreakClass::ZeroWidthJoiner
        )
    };
    let mut after = after.chars();
    let Some(next) = after.next().filter(|c| {
        matches!(
            class(*c),
            BreakClass::OpenPunctuation | BreakClass::Prefix | BreakClass::Postfix
        )
    }) else {
        // Also keeps the search below from running once for each of many combining marks.
        return false;
    };
    let mut before = before.chars().rev().filter(|c| !attached(c));
    let Some(last) = before.next() else {
        return false;
    };
    match (class(last), class(next)) {
        (
            BreakClass::Alphabetic
            | BreakClass::Ambiguous
            | BreakClass::HebrewLetter
            | BreakClass::Numeric,
            BreakClass::OpenPunctuation,
        ) => is_east_asian(next),
        (BreakClass::Prefix | BreakClass::Postfix, BreakClass::OpenPunctuation) => {
            is_east_asian(next) && after.next().map(class) != Some(BreakClass::Numeric)
        }
        (BreakClass::ClosePunctuation, BreakClass::Prefix | BreakClass::Postfix) => {
            let mut before = before.map(class);
            let first =
                before.find(|c| !matches!(c, BreakClass::Symbol | BreakClass::InfixSeparator));
            is_east_asian(last) && first != Some(BreakClass::Numeric)
        }
        _ => false,
    }
}

/// Whether a punctuation mark belongs to East Asian text, by the East_Asian_Width property.
fn is_east_asian(c: char) -> bool {
    matches!(c, '\u{3000}'..='\u{303F}' | '\u{FE10}'..='\u{FE6F}' | '\u{FF00}'..='\u{FF65}')
}

fn trim_right(text: &str) -> &str {
    text.trim_end_matches(is_breaking_space)
}

/// Splits text into words, single breaking spaces and newlines. `\r\n` is one token.
pub fn tokenize(text: &str, line_break: LineBreak) -> Vec<&str> {
    let mut breaks = match line_break {
        LineBreak::Pixi => Vec::new(),
        LineBreak::Unicode => unicode_linebreak::linebreaks(text).map(|b| b.0).collect(),
    }
    .into_iter()
    .peekable();

    let mut tokens = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();

    while let Some((at, c)) = chars.next() {
        let mut end = at + c.len_utf8();

        if is_breaking_space(c) || is_newline(c) {
            if start < at {
                tokens.push(&text[start..at]);
            }
            if c == '\r' && chars.next_if(|next| next.1 == '\n').is_some() {
                end += 1;
            }
            tokens.push(&text[at..end]);
            start = end;
            continue;
        }

        let can_break = match line_break {
            LineBreak::Pixi => is_break_after(c),
            LineBreak::Unicode => {
                while breaks.next_if(|b| *b < end).is_some() {}
                // Browsers keep addresses whole, unlike the Unicode default.
                let next = chars.peek().map(|next| next.1);
                let in_address = c == '/' && next.is_some_and(|next| next.is_ascii());
                let missed = || is_missed_break(&text[..end], &text[end..]);
                !in_address && (breaks.peek() == Some(&end) || missed())
            }
        };
        let before_word = chars
            .peek()
            .is_some_and(|next| !is_breaking_space(next.1) && !is_newline(next.1));
        if can_break && before_word {
            tokens.push(&text[start..end]);
            start = end;
        }
    }

    if start < text.len() {
        tokens.push(&text[start..]);
    }
    tokens
}

/// How far a line may exceed the width. Rounding errors must not wrap text that fits exactly, such as
/// whole characters in a box sized in ems.
fn tolerance(rules: LineBreak) -> f64 {
    match rules {
        // Just enough for these errors, because upstream has no tolerance.
        LineBreak::Pixi => 1.0 / 512.0,
        // Browsers lay out in units of 1/64 pixel.
        LineBreak::Unicode => 1.0 / 64.0,
    }
}

pub struct WrapOptions {
    pub width: f32,
    pub letter_spacing: f32,
    pub break_words: bool,
    pub white_space: WhiteSpace,
    pub line_break: LineBreak,
}

struct Wrapper<'a, F> {
    measure: F,
    letter_spacing: f64,
    widths: HashMap<&'a str, f64>,
    lines: Vec<String>,
    line: String,
    width: f64,
}

impl<'a, F: FnMut(&str) -> f32> Wrapper<'a, F> {
    /// Includes one letter space after the last cluster.
    fn width_of(&mut self, token: &'a str) -> f64 {
        if let Some(width) = self.widths.get(token) {
            return *width;
        }
        let advance = f64::from((self.measure)(token));
        // Zero-width tokens get no spacing, as upstream.
        let spacing = if advance > 0.0 {
            token.graphemes(true).count().saturating_sub(1) as f64 * self.letter_spacing
        } else {
            0.0
        };
        let width = advance + spacing + self.letter_spacing;
        self.widths.insert(token, width);
        width
    }

    fn end_line(&mut self) {
        self.lines.push(trim_right(&self.line).to_owned());
        self.line.clear();
        self.width = 0.0;
    }
}

/// Breaks `text` into lines no wider than `options.width` where possible. `measure` returns the
/// advance width of a string without letter spacing. Always returns at least one line.
pub fn word_wrap(
    text: &str,
    options: &WrapOptions,
    measure: impl FnMut(&str) -> f32,
) -> Vec<String> {
    let collapse_spaces = options.white_space.collapses_spaces();
    let collapse_newlines = options.white_space.collapses_newlines();
    let letter_spacing = f64::from(options.letter_spacing);
    // Token widths carry a letter space after their last cluster, which the end of a line does not.
    let max_width = f64::from(options.width) + letter_spacing + tolerance(options.line_break);

    let mut can_prepend_spaces = !collapse_spaces;
    let mut out = Wrapper {
        measure,
        letter_spacing,
        widths: HashMap::new(),
        lines: Vec::new(),
        line: String::new(),
        width: 0.0,
    };

    for mut token in tokenize(text, options.line_break) {
        if token.starts_with(is_newline) {
            if !collapse_newlines {
                out.end_line();
                can_prepend_spaces = !collapse_spaces;
                continue;
            }
            token = " ";
        }

        let is_space = token.starts_with(is_breaking_space);
        if collapse_spaces && is_space && out.line.ends_with(is_breaking_space) {
            continue;
        }

        let token_width = out.width_of(token);

        if token_width > max_width {
            if !out.line.is_empty() {
                out.end_line();
            }

            if options.break_words {
                for cluster in token.graphemes(true) {
                    let cluster_width = out.width_of(cluster);
                    if cluster_width + out.width > max_width {
                        out.end_line();
                        can_prepend_spaces = false;
                    }
                    out.line.push_str(cluster);
                    out.width += cluster_width;
                }
            } else {
                out.lines.push(trim_right(token).to_owned());
                can_prepend_spaces = false;
            }
        } else {
            if token_width + out.width > max_width {
                can_prepend_spaces = false;
                out.end_line();
            }
            if !out.line.is_empty() || !is_space || can_prepend_spaces {
                out.line.push_str(token);
                out.width += token_width;
            }
        }
    }

    if !trim_right(&out.line).is_empty() || out.lines.is_empty() {
        out.end_line();
    }
    out.lines
}

/// Splits at `\n`, `\r` and `\r\n`, keeping empty lines.
pub fn split_lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(is_newline) {
        lines.push(&rest[..at]);
        let newline = if rest[at..].starts_with("\r\n") { 2 } else { 1 };
        rest = &rest[at + newline..];
    }
    lines.push(rest);
    lines
}

#[cfg(test)]
mod tests;
