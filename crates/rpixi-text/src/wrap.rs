// Ported from PixiJS v8.24.0: src/scene/text/canvas/utils/textTokenization.ts, wordWrap.ts and measureTaggedText.ts
//! Greedy line wrapping. Independent of fonts: widths come from a callback.

use std::ops::Range;

use unicode_linebreak::{BreakClass, break_property};
use unicode_segmentation::UnicodeSegmentation;

use crate::style::{BreakRules, LineBreak, TextStyle, finite, non_negative};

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
    let mut tokens = Vec::new();
    tokenize_with(text, line_break, |token| tokens.push(&text[token]));
    tokens
}

fn tokenize_with(text: &str, line_break: LineBreak, mut push: impl FnMut(Range<usize>)) {
    let breaks: Vec<usize> = match line_break {
        LineBreak::Pixi => Vec::new(),
        LineBreak::Unicode => unicode_linebreak::linebreaks(text).map(|b| b.0).collect(),
    };
    let mut breaks = breaks.into_iter().peekable();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();

    while let Some((at, c)) = chars.next() {
        let mut end = at + c.len_utf8();

        if is_breaking_space(c) || is_newline(c) {
            if start < at {
                push(start..at);
            }
            if c == '\r' && chars.next_if(|next| next.1 == '\n').is_some() {
                end += 1;
            }
            push(at..end);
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
            push(start..end);
            start = end;
        }
    }

    if start < text.len() {
        push(start..text.len());
    }
}

/// How far a line may exceed the width. Rounding errors must not wrap text that fits exactly, such as
/// whole characters in a box sized in ems.
const fn tolerance(rules: LineBreak) -> f64 {
    match rules {
        // Just enough for these errors, because upstream has no tolerance.
        LineBreak::Pixi => 1.0 / 512.0,
        // Browsers lay out in units of 1/64 pixel.
        LineBreak::Unicode => 1.0 / 64.0,
    }
}

/// A piece of a line in one style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Run {
    /// Number of the style.
    pub style: usize,
    /// Bytes of the text that the run belongs to.
    pub text: Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Line {
    pub text: Range<usize>,
    pub runs: Range<usize>,
}

/// Text that is split into lines. Nothing stands for the newlines and the spaces removed by wrapping.
#[derive(Debug, Clone, Default)]
pub(crate) struct Lines {
    pub text: String,
    pub runs: Vec<Run>,
    pub lines: Vec<Line>,
}

impl Lines {
    pub fn clear(&mut self) {
        self.text.clear();
        self.runs.clear();
        self.lines.clear();
    }

    fn line_start(&self) -> usize {
        self.lines.last().map_or(0, |line| line.text.end)
    }

    fn first_run(&self) -> usize {
        self.lines.last().map_or(0, |line| line.runs.end)
    }

    /// The text of the unfinished line.
    fn line(&self) -> &str {
        &self.text[self.line_start()..]
    }

    /// Adds to the unfinished line, and to its last run if that has the same style.
    pub fn push(&mut self, text: &str, style: usize) {
        let first = self.first_run();
        let same = self.runs[first..]
            .last()
            .is_some_and(|run| run.style == style);
        if same {
            self.text.push_str(text);
            let end = self.text.len();
            if let Some(run) = self.runs.last_mut() {
                run.text.end = end;
            }
        } else {
            self.push_run(text, style);
        }
    }

    /// Adds a run of its own to the unfinished line.
    pub fn push_run(&mut self, text: &str, style: usize) {
        let start = self.text.len();
        self.text.push_str(text);
        self.runs.push(Run {
            style,
            text: start..self.text.len(),
        });
    }

    /// Removes breaking spaces from the end of the last run.
    fn trim(&mut self) {
        let first = self.first_run();
        let Some(run) = self.runs[first..].last_mut() else {
            return;
        };
        let kept = trim_right(&self.text[run.text.clone()]);
        run.text.end = run.text.start + kept.len();
        let (end, is_empty) = (run.text.end, run.text.is_empty());
        self.text.truncate(end);
        if is_empty {
            self.runs.pop();
        }
    }

    pub fn end_line(&mut self) {
        let line = Line {
            text: self.line_start()..self.text.len(),
            runs: self.first_run()..self.runs.len(),
        };
        self.lines.push(line);
    }

    fn end_trimmed_line(&mut self) {
        self.trim();
        self.end_line();
    }
}

/// The parts of a style that wrapping depends on.
struct Limits<'a> {
    /// Widths of tokens carry a letter space after their last cluster, which the end of a line does not.
    width: f64,
    letter_spacing: f64,
    collapse_spaces: bool,
    collapse_newlines: bool,
    line_break: LineBreak,
    break_words: bool,
    rules: Option<&'a dyn BreakRules>,
}

impl<'a> Limits<'a> {
    fn new(style: &'a TextStyle) -> Self {
        let letter_spacing = f64::from(finite(style.letter_spacing));
        let tolerance = tolerance(style.line_break);
        Self {
            width: f64::from(non_negative(style.word_wrap_width)) + letter_spacing + tolerance,
            letter_spacing,
            collapse_spaces: style.white_space.collapses_spaces(),
            collapse_newlines: style.white_space.collapses_newlines(),
            line_break: style.line_break,
            break_words: style.break_words,
            rules: style.break_rules.as_ref().map(|rules| &*rules.0),
        }
    }

    /// Calls `part` with the pieces of a word that must stay together.
    fn split(&self, word: &str, mut part: impl FnMut(&str)) {
        let Some(rules) = self.rules else {
            word.graphemes(true).for_each(part);
            return;
        };
        let parts = rules
            .split_word(word)
            .unwrap_or_else(|| word.graphemes(true).collect());
        let mut group = String::new();
        let mut first = 0;
        for (index, current) in parts.iter().enumerate() {
            group.push_str(current);
            let joined = parts
                .get(index + 1)
                .is_some_and(|next| !rules.can_break_between(current, next, word, first));
            if !joined {
                part(&group);
                group.clear();
                first = index + 1;
            }
        }
    }
}

/// Breaks `text` into lines no wider than `style.word_wrap_width` where possible. `measure` returns the advance width
/// of a string with the letter spaces within it. Adds at least one line to `out`.
pub(crate) fn word_wrap(
    text: &str,
    style: &TextStyle,
    mut measure: impl FnMut(&str) -> f64,
    out: &mut Lines,
) {
    let limits = Limits::new(style);
    let mut width_of = |token: &str| measure(token) + limits.letter_spacing;
    let mut can_prepend_spaces = !limits.collapse_spaces;
    let mut width = 0.0;
    let first_line = out.lines.len();

    tokenize_with(text, limits.line_break, |token| {
        let mut token = &text[token];
        if token.starts_with(is_newline) {
            if !limits.collapse_newlines {
                out.end_trimmed_line();
                width = 0.0;
                can_prepend_spaces = !limits.collapse_spaces;
                return;
            }
            token = " ";
        }

        let is_space = token.starts_with(is_breaking_space);
        if limits.collapse_spaces && is_space && out.line().ends_with(is_breaking_space) {
            return;
        }

        let token_width = width_of(token);

        if token_width > limits.width {
            if !out.line().is_empty() {
                out.end_trimmed_line();
                width = 0.0;
            }

            let can_break = limits.rules.map_or(limits.break_words, |rules| {
                rules.can_break_word(token, limits.break_words)
            });
            if can_break {
                limits.split(token, |part| {
                    let part_width = width_of(part);
                    if part_width + width > limits.width {
                        out.end_trimmed_line();
                        width = 0.0;
                        can_prepend_spaces = false;
                    }
                    out.push(part, 0);
                    width += part_width;
                });
            } else {
                out.push(token, 0);
                out.end_trimmed_line();
                can_prepend_spaces = false;
            }
        } else {
            if token_width + width > limits.width {
                can_prepend_spaces = false;
                out.end_trimmed_line();
                width = 0.0;
            }
            if !out.line().is_empty() || !is_space || can_prepend_spaces {
                out.push(token, 0);
                width += token_width;
            }
        }
    });

    out.trim();
    if !out.line().is_empty() || out.lines.len() == first_line {
        out.end_line();
    }
}

/// Splits at `\n`, `\r` and `\r\n`, keeping empty lines.
pub fn split_lines(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(text);
    std::iter::from_fn(move || {
        let text = rest?;
        let Some(at) = text.find(is_newline) else {
            rest = None;
            return Some(text);
        };
        let newline = if text[at..].starts_with("\r\n") { 2 } else { 1 };
        rest = Some(&text[at + newline..]);
        Some(&text[..at])
    })
}

/// A token of tagged text.
struct StyledToken {
    text: Range<usize>,
    style: usize,
    /// Whether the line must not break before it, because it goes on with the word of the run before.
    continues: bool,
}

/// Breaks every line of `source` into lines no wider than `style.word_wrap_width` where possible. `measure` returns
/// the advance width of a string in the style of that number, with the letter spaces within it.
///
/// Differs from [`word_wrap`] in the same ways as upstream: a word that is too wide keeps its spaces, and spaces that
/// do not fit are left out without beginning a line.
pub(crate) fn word_wrap_tagged(
    source: &Lines,
    style: &TextStyle,
    letter_spacing_of: impl Fn(usize) -> f32,
    mut measure: impl FnMut(&str, usize) -> f64,
    out: &mut Lines,
) {
    let limits = Limits::new(style);
    let mut width_of = |token: &str, style: usize| {
        measure(token, style) + f64::from(finite(letter_spacing_of(style)))
    };
    let mut tokens = Vec::new();

    for line in &source.lines {
        tokens.clear();
        tokenize_runs(source, line, limits.line_break, &mut tokens);

        let first_line = out.lines.len();
        let mut can_prepend_spaces = !limits.collapse_spaces;
        let mut width = 0.0;
        let mut rest = &tokens[..];

        // One word at a time, which may consist of several tokens.
        while let Some(first) = rest.first() {
            let following = rest[1..].iter().take_while(|token| token.continues).count();
            let (word, others) = rest.split_at(1 + following);
            rest = others;

            let is_space = source.text[first.text.clone()].starts_with(is_breaking_space);
            if limits.collapse_spaces && is_space && out.line().ends_with(is_breaking_space) {
                continue;
            }
            let widths = word
                .iter()
                .map(|token| width_of(&source.text[token.text.clone()], token.style));
            let word_width: f64 = widths.sum();

            if word_width > limits.width {
                if width > 0.0 {
                    out.end_trimmed_line();
                    width = 0.0;
                    can_prepend_spaces = false;
                }
                for token in word {
                    let text = &source.text[token.text.clone()];
                    if !limits.break_words {
                        out.push_run(text, token.style);
                        continue;
                    }
                    limits.split(text, |part| {
                        let part_width = width_of(part, token.style);
                        if part_width + width > limits.width {
                            out.end_trimmed_line();
                            width = 0.0;
                            can_prepend_spaces = false;
                        }
                        out.push(part, token.style);
                        width += part_width;
                    });
                }
                if !limits.break_words {
                    out.end_line();
                    can_prepend_spaces = false;
                }
                continue;
            }

            if word_width + width > limits.width {
                if is_space {
                    can_prepend_spaces = false;
                    continue;
                }
                out.end_trimmed_line();
                width = 0.0;
                can_prepend_spaces = false;
            } else if width == 0.0 && is_space && !can_prepend_spaces {
                continue;
            }
            for token in word {
                out.push(&source.text[token.text.clone()], token.style);
            }
            width += word_width;
        }

        out.trim();
        // Blank lines stay.
        if out.runs.len() > out.first_run() || out.lines.len() == first_line {
            out.end_line();
        }
    }
}

fn tokenize_runs(source: &Lines, line: &Line, rules: LineBreak, tokens: &mut Vec<StyledToken>) {
    let runs = &source.runs[line.runs.clone()];
    if rules == LineBreak::Pixi {
        let mut after_word = false;
        for run in runs {
            let mut is_first = true;
            let text = &source.text[run.text.clone()];
            tokenize_with(text, rules, |token| {
                let is_word = !text[token.clone()].starts_with(is_breaking_space);
                tokens.push(StyledToken {
                    text: run.text.start + token.start..run.text.start + token.end,
                    style: run.style,
                    continues: is_first && after_word && is_word,
                });
                after_word = is_word;
                is_first = false;
            });
        }
        return;
    }
    // These rules need the characters on both sides, so they look at the whole line.
    let start = line.text.start;
    let mut runs = runs.iter().peekable();
    tokenize_with(&source.text[line.text.clone()], rules, |token| {
        let (mut at, end) = (start + token.start, start + token.end);
        let mut continues = false;
        while at < end {
            while runs.next_if(|run| run.text.end <= at).is_some() {}
            let Some(run) = runs.peek() else { return };
            let part = at..end.min(run.text.end);
            at = part.end;
            tokens.push(StyledToken {
                text: part,
                style: run.style,
                continues,
            });
            continues = true;
        }
    });
}

#[cfg(test)]
mod tests;
