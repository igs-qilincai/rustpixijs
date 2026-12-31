//! Lists of numbers as the SVG standard defines them.

/// Reads from the start of a text. Everything stops at the first mistake.
pub(super) struct Reader<'a> {
    rest: &'a str,
}

impl<'a> Reader<'a> {
    pub const fn new(text: &'a str) -> Self {
        Self { rest: text }
    }

    pub fn rest(&self) -> &'a str {
        self.rest
    }

    pub fn skip_space(&mut self) {
        self.rest = self.rest.trim_ascii_start();
    }

    /// Skips spaces and at most one comma.
    pub fn skip_separator(&mut self) {
        self.skip_space();
        if let Some(rest) = self.rest.strip_prefix(',') {
            self.rest = rest;
            self.skip_space();
        }
    }

    pub fn number(&mut self) -> Option<f64> {
        self.skip_separator();
        let bytes = self.rest.as_bytes();
        let digits = |mut index: usize| {
            while bytes.get(index).is_some_and(u8::is_ascii_digit) {
                index += 1;
            }
            index
        };
        let start = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
        let mut end = digits(start);
        if bytes.get(end) == Some(&b'.') && digits(end + 1) > end + 1 {
            end = digits(end + 1);
        }
        if end == start {
            return None;
        }
        if matches!(bytes.get(end), Some(b'e' | b'E')) {
            let sign = usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
            let exponent = end + 1 + sign;
            if digits(exponent) > exponent {
                end = digits(exponent);
            }
        }
        let (number, rest) = self.rest.split_at(end);
        self.rest = rest;
        number.parse().ok()
    }

    /// A flag of an arc. Nothing has to separate it from what follows.
    pub fn flag(&mut self) -> Option<f64> {
        self.skip_separator();
        let (value, rest) = if let Some(rest) = self.rest.strip_prefix('0') {
            (0.0, rest)
        } else {
            (1.0, self.rest.strip_prefix('1')?)
        };
        self.rest = rest;
        Some(value)
    }

    /// A single letter.
    pub fn letter(&mut self) -> Option<u8> {
        self.skip_space();
        let letter = *self.rest.as_bytes().first()?;
        letter.is_ascii_alphabetic().then(|| {
            self.rest = &self.rest[1..];
            letter
        })
    }

    /// The name in front of a parenthesis and what is inside.
    pub fn function(&mut self) -> Option<(&'a str, Reader<'a>)> {
        self.skip_separator();
        let (name, rest) = self.rest.split_once('(')?;
        let (arguments, rest) = rest.split_once(')')?;
        self.rest = rest;
        Some((name.trim(), Reader::new(arguments)))
    }
}

impl Iterator for Reader<'_> {
    type Item = f64;

    fn next(&mut self) -> Option<f64> {
        self.number()
    }
}

/// A length in pixels. Percentages refer to `whole`, and fonts have a size of 16 pixels.
pub(super) fn length(text: &str, whole: f64) -> Option<f64> {
    let mut reader = Reader::new(text);
    let number = reader.number()?;
    let unit = match reader.rest().trim().to_ascii_lowercase().as_str() {
        "" | "px" => 1.0,
        "%" => whole / 100.0,
        "pt" => 96.0 / 72.0,
        "pc" | "em" | "rem" => 16.0,
        "ex" | "ch" => 8.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "q" => 96.0 / 101.6,
        _ => return None,
    };
    Some(number * unit)
}
