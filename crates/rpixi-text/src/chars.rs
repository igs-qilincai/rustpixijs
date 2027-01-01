// Ported from PixiJS v8.24.0: src/scene/text/canvas/utils/textTokenization.ts
//! Characters with a meaning for line breaks.

pub fn is_newline(c: char) -> bool {
    matches!(c, '\n' | '\r')
}

/// Whitespace a line can break at. Excludes no-break spaces.
#[cfg(feature = "text")]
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
pub(crate) fn is_break_after(c: char) -> bool {
    matches!(c, '-' | '\u{2010}' | '\u{2013}' | '\u{2014}' | '\u{00AD}')
}
