//! Finds the test cases of an upstream test file, and values in upstream scene files.
//!
//! This reads just enough TypeScript to tell code from strings, comments and regular expressions.

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Word(String),
    Text(String),
    Number(String),
    Regex,
    Punct(char),
}

impl Token {
    fn is(&self, punct: char) -> bool {
        *self == Self::Punct(punct)
    }
}

/// The full names of all cases in a file, in order: the titles of the enclosing `describe` blocks and
/// of the case, joined with ` > `. Cases of `it.each` count once.
pub fn case_names(source: &str) -> Vec<String> {
    let tokens = tokenize(source);
    let mut names = Vec::new();
    // Titles of the open `describe` blocks and the nesting depth inside their parentheses.
    let mut blocks: Vec<(String, usize)> = Vec::new();
    let mut depth = 0usize;
    let mut position = 0;
    while let Some(token) = tokens.get(position) {
        match token {
            Token::Punct('(' | '[' | '{') => depth += 1,
            Token::Punct(')' | ']' | '}') => {
                depth = depth.saturating_sub(1);
                while blocks.last().is_some_and(|(_, inside)| depth < *inside) {
                    blocks.pop();
                }
            }
            Token::Word(word) if position == 0 || !tokens[position - 1].is('.') => {
                let kind = Kind::of(word);
                if let Some((title, open)) = kind.and_then(|_| title(&tokens, position + 1)) {
                    match kind {
                        Some(Kind::Block) => {
                            blocks.push((title, depth + 1));
                            depth += 1;
                            position = open;
                        }
                        _ => {
                            let titles = blocks.iter().map(|(title, _)| title.as_str());
                            let full: Vec<_> = titles.chain([title.as_str()]).collect();
                            names.push(full.join(" > "));
                        }
                    }
                }
            }
            _ => {}
        }
        position += 1;
    }
    names
}

#[derive(Clone, Copy)]
enum Kind {
    Block,
    Case,
}

impl Kind {
    fn of(word: &str) -> Option<Self> {
        match word {
            "it" | "test" | "xit" | "fit" | "xtest" | "itLocalOnly" => Some(Self::Case),
            // Also local aliases such as `describeLocalOnly`.
            _ if word.starts_with("describe") || word == "xdescribe" => Some(Self::Block),
            _ => None,
        }
    }
}

/// Reads `.each<T>(table)('title'` and returns the title with the position of the opening
/// parenthesis before it.
fn title(tokens: &[Token], mut at: usize) -> Option<(String, usize)> {
    while tokens.get(at)?.is('.') {
        let modifier = tokens.get(at + 1)?;
        at += 2;
        if *modifier == Token::Word("each".to_owned()) {
            if tokens.get(at)?.is('<') {
                at = skip_group(tokens, at, &['<'], &['>'])?;
            }
            at = match tokens.get(at)? {
                Token::Text(_) => at + 1,
                _ => skip_group(tokens, at, &['(', '[', '{'], &[')', ']', '}'])?,
            };
        }
    }
    let open = at;
    if !tokens.get(open)?.is('(') {
        return None;
    }
    let mut title = String::new();
    loop {
        let Token::Text(part) = tokens.get(at + 1)? else {
            return None;
        };
        title.push_str(part);
        at += 2;
        if !tokens.get(at)?.is('+') {
            return Some((title, open));
        }
    }
}

fn skip_group(tokens: &[Token], mut at: usize, open: &[char], close: &[char]) -> Option<usize> {
    let mut depth = 0usize;
    loop {
        if let Token::Punct(punct) = tokens.get(at)? {
            if open.contains(punct) {
                depth += 1;
            } else if close.contains(punct) {
                depth = depth.checked_sub(1)?;
            }
        }
        at += 1;
        if depth == 0 {
            return Some(at);
        }
    }
}

/// The number assigned to a property, as in `pixelMatch: 500`.
pub fn number_property(source: &str, name: &str) -> Option<u32> {
    tokenize(source).windows(3).find_map(|tokens| match tokens {
        [Token::Word(word), Token::Punct(':'), Token::Number(number)] if word == name => {
            number.parse().ok()
        }
        _ => None,
    })
}

fn tokenize(source: &str) -> Vec<Token> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut at = 0;
    while let Some(&c) = chars.get(at) {
        let next = chars.get(at + 1).copied();
        if c.is_whitespace() {
            at += 1;
        } else if c == '/' && next == Some('/') {
            while chars.get(at).is_some_and(|&c| c != '\n') {
                at += 1;
            }
        } else if c == '/' && next == Some('*') {
            at += 2;
            while at < chars.len() && !(chars[at] == '*' && chars.get(at + 1) == Some(&'/')) {
                at += 1;
            }
            at += 2;
        } else if c == '\'' || c == '"' || c == '`' {
            let (text, end) = quoted(&chars, at);
            tokens.push(Token::Text(text));
            at = end;
        } else if c.is_alphabetic() || c == '_' || c == '$' {
            let start = at;
            while chars
                .get(at)
                .is_some_and(|&c| c.is_alphanumeric() || c == '_' || c == '$')
            {
                at += 1;
            }
            tokens.push(Token::Word(chars[start..at].iter().collect()));
        } else if c.is_ascii_digit() {
            let start = at;
            while chars
                .get(at)
                .is_some_and(|&c| c.is_alphanumeric() || c == '.' || c == '_')
            {
                at += 1;
            }
            tokens.push(Token::Number(chars[start..at].iter().collect()));
        } else if c == '/' && starts_regex(tokens.last()) {
            at = skip_regex(&chars, at);
            tokens.push(Token::Regex);
        } else {
            tokens.push(Token::Punct(c));
            at += 1;
        }
    }
    tokens
}

/// A slash divides after a value and starts a regular expression everywhere else.
fn starts_regex(previous: Option<&Token>) -> bool {
    match previous {
        None => true,
        Some(Token::Punct(c)) => !matches!(c, ')' | ']' | '}'),
        Some(Token::Word(word)) => matches!(word.as_str(), "return" | "typeof" | "case"),
        Some(_) => false,
    }
}

fn skip_regex(chars: &[char], start: usize) -> usize {
    let mut at = start + 1;
    let mut in_class = false;
    while let Some(&c) = chars.get(at) {
        match c {
            '\\' => at += 1,
            '[' => in_class = true,
            ']' => in_class = false,
            '/' if !in_class => break,
            _ => {}
        }
        at += 1;
    }
    at += 1;
    while chars.get(at).is_some_and(char::is_ascii_lowercase) {
        at += 1;
    }
    at
}

/// Reads a string that starts at `start` and returns it with the position after it. Substitutions of
/// template strings are kept as written.
fn quoted(chars: &[char], start: usize) -> (String, usize) {
    let quote = chars[start];
    let mut text = String::new();
    let mut at = start + 1;
    while let Some(&c) = chars.get(at) {
        if c == quote {
            return (text, at + 1);
        }
        if c == '\\' {
            if let Some(&escaped) = chars.get(at + 1) {
                text.push(if escaped == 'n' { '\n' } else { escaped });
            }
            at += 2;
        } else if quote == '`' && c == '$' && chars.get(at + 1) == Some(&'{') {
            let end = skip_substitution(chars, at + 1);
            text.extend(&chars[at..end.min(chars.len())]);
            at = end;
        } else {
            text.push(c);
            at += 1;
        }
    }
    (text, at)
}

fn skip_substitution(chars: &[char], open: usize) -> usize {
    let mut depth = 0usize;
    let mut at = open;
    while let Some(&c) = chars.get(at) {
        match c {
            '\'' | '"' | '`' => {
                at = quoted(chars, at).1;
                continue;
            }
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        at += 1;
        if depth == 0 {
            break;
        }
    }
    at
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_nested_cases() {
        let source = r#"
            describe('A', () =>
            {
                it('one', () => { expect(a / b).toBe(1); }); // it('no', () => {});
                describe("B", () => { it.each([[1, ')']])('two %i', (n) => {}); });
                it(`three ${x ? 'it(' : '}'}`, async () => { s.replace(/it\('/g, ''); });
                /* it('no', () => {}); */
            });
            it('four, it\'s' + ' long', () => { model.it('no'); });
        "#;
        assert_eq!(
            case_names(source),
            [
                "A > one",
                "A > B > two %i",
                "A > three ${x ? 'it(' : '}'}",
                "four, it's long",
            ]
        );
    }

    #[test]
    fn finds_cases_behind_aliases_and_type_arguments() {
        let source = "
            describeLocalOnly('A', () => { itLocalOnly('one', () => {}); });
            it.each<[1 | 2, Foo<Bar>]>([[1, 1]])('two', () => {});
            describeRenderer(() => create());
            it.skip('three', () => {});
        ";
        assert_eq!(case_names(source), ["A > one", "two", "three"]);
    }

    #[test]
    fn reads_number_properties() {
        let source = "{ /* pixelMatch: 1 */ it: 'pixelMatch: 2', pixelMatch: 500, skip: true }";
        assert_eq!(number_property(source, "pixelMatch"), Some(500));
        assert_eq!(number_property(source, "skip"), None);
    }

    #[test]
    fn tolerates_unfinished_input() {
        for source in [
            "it('",
            "`${",
            "/* ",
            "describe(",
            "it.each<",
            "/[",
            "it('a' +",
        ] {
            assert!(case_names(source).is_empty(), "{source}");
        }
    }
}
