// Ported from colord v2.11.0 src/parse.ts (MIT, see THIRD_PARTY_NOTICES.md).
// Ported from colord v2.11.0 src/helpers.ts (MIT, see THIRD_PARTY_NOTICES.md).
// Ported from colord v2.11.0 src/colorModels/{hex,rgb,rgbString,hsl,hslString,hsv}.ts (MIT, see THIRD_PARTY_NOTICES.md).

use super::names;

/// Red, green and blue from 0 to 255, alpha from 0 to 1.
pub(super) type Rgba = [f64; 4];

/// Parses a CSS color, or bare hex digits with an optional `0x` prefix as PixiJS accepts them.
pub(super) fn parse(text: &str) -> Option<Rgba> {
    if let Some(digits) = pixi_hex_digits(text) {
        return parse_hex_digits(digits);
    }

    let text = text.trim_matches(is_whitespace);
    text.strip_prefix('#')
        .and_then(parse_hex_digits)
        .or_else(|| parse_rgb_function(text))
        .or_else(|| parse_hsl_function(text))
        .or_else(|| parse_name(text))
}

/// The digits of a hex color PixiJS normalizes itself: `/^(#|0x)?(([a-f0-9]{3}){1,2}([a-f0-9]{2})?)$/i`.
fn pixi_hex_digits(text: &str) -> Option<&str> {
    let digits = ["#", "0x", "0X"]
        .iter()
        .find_map(|prefix| text.strip_prefix(prefix))
        .unwrap_or(text);
    let matches =
        matches!(digits.len(), 3 | 5 | 6 | 8) && digits.bytes().all(|b| b.is_ascii_hexdigit());
    matches.then_some(digits)
}

fn parse_hex_digits(digits: &str) -> Option<Rgba> {
    let nibbles: Vec<u32> = digits
        .chars()
        .map(|digit| digit.to_digit(16))
        .collect::<Option<_>>()?;
    let bytes: Vec<f64> = match nibbles.len() {
        3 | 4 => nibbles.iter().map(|&n| f64::from(n * 0x11)).collect(),
        6 | 8 => nibbles
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&[high, low]| f64::from((high << 4) | low))
            .collect(),
        _ => return None,
    };
    let alpha = bytes.get(3).map_or(1.0, |alpha| alpha / 255.0);
    Some([bytes[0], bytes[1], bytes[2], alpha])
}

fn parse_name(text: &str) -> Option<Rgba> {
    let name = text.to_lowercase();
    if name == "transparent" {
        return Some([0.0; 4]);
    }
    let [_, r, g, b] = names::find(&name)?.to_be_bytes().map(f64::from);
    Some([r, g, b, 1.0])
}

fn parse_rgb_function(text: &str) -> Option<Rgba> {
    let arguments = function_arguments(text, "rgb")?;
    Syntax::ALL.into_iter().find_map(|syntax| {
        let mut scanner = Scanner::new(arguments);
        let (r, r_percent) = scanner.number_or_percentage()?;
        scanner.separator(syntax)?;
        let (g, g_percent) = scanner.number_or_percentage()?;
        scanner.separator(syntax)?;
        let (b, b_percent) = scanner.number_or_percentage()?;
        let a = scanner.alpha(syntax)?;
        if r_percent != g_percent || g_percent != b_percent {
            return None;
        }

        let unit = if r_percent { 100.0 / 255.0 } else { 1.0 };
        Some(clamp_rgba([r / unit, g / unit, b / unit, a]))
    })
}

fn parse_hsl_function(text: &str) -> Option<Rgba> {
    let arguments = function_arguments(text, "hsl")?;
    Syntax::ALL.into_iter().find_map(|syntax| {
        let mut scanner = Scanner::new(arguments);
        let h = scanner.angle()?;
        scanner.separator(syntax)?;
        let s = scanner.percentage()?;
        scanner.separator(syntax)?;
        let l = scanner.percentage()?;
        let a = scanner.alpha(syntax)?;
        Some(from_hsla([h, s, l, a]))
    })
}

/// The text between the parentheses of `name(...)` or `namea(...)`.
fn function_arguments<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    let (function, arguments) = text.strip_suffix(')')?.split_once('(')?;
    let base = function.strip_suffix(['a', 'A']).unwrap_or(function);
    base.eq_ignore_ascii_case(name).then_some(arguments)
}

#[derive(Clone, Copy)]
enum Syntax {
    /// `r, g, b, a`
    Comma,
    /// `r g b / a`
    Space,
}

impl Syntax {
    const ALL: [Self; 2] = [Self::Comma, Self::Space];
}

struct Scanner<'a> {
    rest: &'a str,
}

impl<'a> Scanner<'a> {
    fn new(arguments: &'a str) -> Self {
        let mut scanner = Self { rest: arguments };
        scanner.skip_whitespace();
        scanner
    }

    /// Returns whether there was any whitespace.
    fn skip_whitespace(&mut self) -> bool {
        let rest = self.rest.trim_start_matches(is_whitespace);
        let skipped = rest.len() != self.rest.len();
        self.rest = rest;
        skipped
    }

    fn eat(&mut self, expected: char) -> bool {
        match self.rest.strip_prefix(expected) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    /// Matches `[+-]?(\d*\.\d+|\d+)`. Exponents and a trailing dot are not part of a number.
    fn number(&mut self) -> Option<f64> {
        let bytes = self.rest.as_bytes();
        let digits_from = |start: usize| {
            let digits = bytes[start..].iter().take_while(|b| b.is_ascii_digit());
            digits.count()
        };
        let start = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
        let mut end = start + digits_from(start);
        if bytes.get(end) == Some(&b'.') {
            let fraction = digits_from(end + 1);
            if fraction > 0 {
                end += 1 + fraction;
            }
        }
        if end == start {
            return None;
        }

        let (number, rest) = self.rest.split_at(end);
        self.rest = rest;
        number.parse().ok()
    }

    fn number_or_percentage(&mut self) -> Option<(f64, bool)> {
        let number = self.number()?;
        Some((number, self.eat('%')))
    }

    fn percentage(&mut self) -> Option<f64> {
        let (number, percent) = self.number_or_percentage()?;
        percent.then_some(number)
    }

    /// An angle in degrees. As in colord, units match in any case but are only converted if they
    /// are lowercase; otherwise the number is taken as degrees.
    fn angle(&mut self) -> Option<f64> {
        const UNITS: [(&str, f64); 4] = [
            ("deg", 1.0),
            ("rad", 360.0 / (std::f64::consts::PI * 2.0)),
            ("grad", 360.0 / 400.0),
            ("turn", 360.0),
        ];

        let number = self.number()?;
        for (name, degrees) in UNITS {
            let Some((unit, rest)) = self.rest.split_at_checked(name.len()) else {
                continue;
            };
            if unit.eq_ignore_ascii_case(name) {
                self.rest = rest;
                return Some(if unit == name {
                    number * degrees
                } else {
                    number
                });
            }
        }
        Some(number)
    }

    fn separator(&mut self, syntax: Syntax) -> Option<()> {
        let spaced = self.skip_whitespace();
        let separated = match syntax {
            Syntax::Comma => {
                let comma = self.eat(',');
                self.skip_whitespace();
                comma
            }
            Syntax::Space => spaced,
        };
        separated.then_some(())
    }

    /// The optional alpha and the end of the arguments.
    fn alpha(&mut self, syntax: Syntax) -> Option<f64> {
        self.skip_whitespace();
        if self.rest.is_empty() {
            return Some(1.0);
        }

        let delimiter = match syntax {
            Syntax::Comma => ',',
            Syntax::Space => '/',
        };
        if !self.eat(delimiter) {
            return None;
        }
        self.skip_whitespace();
        let (alpha, percent) = self.number_or_percentage()?;
        self.skip_whitespace();
        let alpha = if percent { alpha / 100.0 } else { alpha };
        self.rest.is_empty().then_some(alpha)
    }
}

/// Whitespace as defined by JavaScript, which differs from Rust in two characters.
fn is_whitespace(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

/// NaN becomes the lower bound.
fn clamp(value: f64, high: f64) -> f64 {
    if value > high {
        high
    } else if value > 0.0 {
        value
    } else {
        0.0
    }
}

fn clamp_hue(degrees: f64) -> f64 {
    let degrees = if degrees.is_finite() {
        degrees % 360.0
    } else {
        0.0
    };
    if degrees < 0.0 {
        degrees + 360.0
    } else {
        degrees
    }
}

pub(super) fn clamp_rgba([r, g, b, a]: Rgba) -> Rgba {
    [
        clamp(r, 255.0),
        clamp(g, 255.0),
        clamp(b, 255.0),
        clamp(a, 1.0),
    ]
}

/// Hue in degrees, saturation and lightness from 0 to 100, alpha from 0 to 1.
pub(super) fn from_hsla([h, s, l, a]: [f64; 4]) -> Rgba {
    let s = clamp(s, 100.0);
    let l = clamp(l, 100.0);
    let s = s * ((if l < 50.0 { l } else { 100.0 - l }) / 100.0);
    let saturation = if s > 0.0 {
        ((2.0 * s) / (l + s)) * 100.0
    } else {
        0.0
    };
    hsva_to_rgba([clamp_hue(h), saturation, l + s, clamp(a, 1.0)])
}

/// Hue in degrees, saturation and value from 0 to 100, alpha from 0 to 1.
pub(super) fn from_hsva([h, s, v, a]: [f64; 4]) -> Rgba {
    hsva_to_rgba([
        clamp_hue(h),
        clamp(s, 100.0),
        clamp(v, 100.0),
        clamp(a, 1.0),
    ])
}

/// Expects values in range.
fn hsva_to_rgba([h, s, v, a]: [f64; 4]) -> Rgba {
    let h = (h / 360.0) * 6.0;
    let s = s / 100.0;
    let v = v / 100.0;

    let sector = h.floor();
    let b = v * (1.0 - s);
    let c = v * (1.0 - (h - sector) * s);
    let d = v * (1.0 - (1.0 - h + sector) * s);
    let [r, g, b] = match sector as u8 {
        1 => [c, v, b],
        2 => [b, v, d],
        3 => [b, c, v],
        4 => [d, b, v],
        5 => [v, b, c],
        // A hue just below 360 degrees can round up to the sixth sector, which is the first.
        _ => [v, d, b],
    };
    [r * 255.0, g * 255.0, b * 255.0, a]
}
