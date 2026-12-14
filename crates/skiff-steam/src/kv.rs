//! Valve's text KeyValues ("VDF"), as Steam's own files are written:
//! `"key" "value"` pairs and `"key" { … }` blocks, `//` comments, and `\"`,
//! `\\`, `\n` and `\t` inside quotes. Keys are matched regardless of case,
//! as Steam does.

/// A value: text, or a block of keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    /// A text value.
    Text(String),
    /// A block, by lower-cased key, in order.
    Block(Block),
}

/// A block's keys (lower-cased) and values, in the file's order: an install
/// script's steps run in the order it gives them. A key given twice keeps
/// the first.
pub type Block = indexmap::IndexMap<String, Value>;

impl Value {
    /// The block under `key`, if it's a block.
    pub fn block(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Block(block) => block
                .get(&key.to_lowercase())
                .filter(|value| matches!(value, Value::Block(_))),
            Value::Text(_) => None,
        }
    }

    /// The text under `key`, if it's text.
    pub fn text(&self, key: &str) -> Option<&str> {
        match self {
            Value::Block(block) => match block.get(&key.to_lowercase())? {
                Value::Text(text) => Some(text),
                Value::Block(_) => None,
            },
            Value::Text(_) => None,
        }
    }

    /// The block's entries, if it's a block.
    pub fn entries(&self) -> impl Iterator<Item = (&str, &Value)> {
        let block = match self {
            Value::Block(block) => Some(block),
            Value::Text(_) => None,
        };
        block
            .into_iter()
            .flat_map(|block| block.iter().map(|(key, value)| (key.as_str(), value)))
    }
}

/// Reads a whole file's text: its top-level keys, as one block.
pub fn parse(text: &str) -> Option<Value> {
    let mut tokens = Tokens {
        rest: text.trim_start_matches('\u{feff}'),
    };
    let block = read_block(&mut tokens, 0)?;
    Some(Value::Block(block))
}

#[derive(Debug, PartialEq)]
enum Token {
    Text(String),
    Open,
    Close,
}

struct Tokens<'a> {
    rest: &'a str,
}

impl Tokens<'_> {
    fn next(&mut self) -> Option<Token> {
        loop {
            self.rest = self.rest.trim_start();
            if let Some(after) = self.rest.strip_prefix("//") {
                self.rest = after.split_once('\n').map_or("", |(_, rest)| rest);
                continue;
            }
            break;
        }
        let mut chars = self.rest.chars();
        let first = chars.next()?;
        match first {
            '{' => {
                self.rest = &self.rest[1..];
                Some(Token::Open)
            }
            '}' => {
                self.rest = &self.rest[1..];
                Some(Token::Close)
            }
            '"' => {
                let mut text = String::new();
                let mut escaped = false;
                for (at, c) in self.rest.char_indices().skip(1) {
                    if escaped {
                        match c {
                            'n' => text.push('\n'),
                            't' => text.push('\t'),
                            '\\' | '"' => text.push(c),
                            // Not an escape: the backslash stays (a Windows
                            // path written plainly).
                            other => {
                                text.push('\\');
                                text.push(other);
                            }
                        }
                        escaped = false;
                    } else if c == '\\' {
                        escaped = true;
                    } else if c == '"' {
                        self.rest = &self.rest[at + 1..];
                        return Some(Token::Text(text));
                    } else {
                        text.push(c);
                    }
                }
                // Unclosed: what's left is the text.
                self.rest = "";
                Some(Token::Text(text))
            }
            _ => {
                // A bare word, up to white space or a brace.
                let end = self
                    .rest
                    .find(|c: char| c.is_whitespace() || c == '{' || c == '}' || c == '"')
                    .unwrap_or(self.rest.len());
                let word = self.rest[..end].to_owned();
                self.rest = &self.rest[end..];
                Some(Token::Text(word))
            }
        }
    }
}

fn read_block(tokens: &mut Tokens<'_>, depth: u32) -> Option<Block> {
    if depth > 64 {
        return None;
    }
    let mut block = Block::new();
    loop {
        let key = match tokens.next() {
            Some(Token::Text(key)) => key,
            Some(Token::Close) if depth != 0 => return Some(block),
            None if depth == 0 => return Some(block),
            _ => return None,
        };
        let value = match tokens.next()? {
            Token::Text(text) => Value::Text(text),
            Token::Open => Value::Block(read_block(tokens, depth + 1)?),
            Token::Close => return None,
        };
        block.entry(key.to_lowercase()).or_insert(value);
    }
}

/// Reads Valve's binary KeyValues (a stats schema): each entry a type byte,
/// a NUL-ended key, then its value. Numbers come back as text, as the text
/// form has them. `None` if it's damaged.
pub fn parse_binary(bytes: &[u8]) -> Option<Value> {
    let mut at = 0;
    let block = read_binary_block(bytes, &mut at, 0)?;
    Some(Value::Block(block))
}

fn read_binary_block(bytes: &[u8], at: &mut usize, depth: u32) -> Option<Block> {
    if depth > 64 {
        return None;
    }
    let mut block = Block::new();
    loop {
        let Some(&kind) = bytes.get(*at) else {
            // The outermost block may simply end.
            return (depth == 0).then_some(block);
        };
        *at += 1;
        // 8 ends a block (11 too, in some files).
        if kind == 8 || kind == 11 {
            return Some(block);
        }
        let key = read_cstring(bytes, at)?;
        let value = match kind {
            0 => Value::Block(read_binary_block(bytes, at, depth + 1)?),
            1 => Value::Text(read_cstring(bytes, at)?),
            2 | 4 | 6 => Value::Text(i32::from_le_bytes(take(bytes, at)?).to_string()),
            3 => Value::Text(f32::from_le_bytes(take(bytes, at)?).to_string()),
            7 => Value::Text(u64::from_le_bytes(take(bytes, at)?).to_string()),
            10 => Value::Text(i64::from_le_bytes(take(bytes, at)?).to_string()),
            5 => {
                // UTF-16, ended by two zero bytes.
                let mut units = Vec::new();
                loop {
                    let unit = u16::from_le_bytes(take(bytes, at)?);
                    if unit == 0 {
                        break;
                    }
                    units.push(unit);
                }
                Value::Text(String::from_utf16_lossy(&units))
            }
            _ => return None,
        };
        block.entry(key.to_lowercase()).or_insert(value);
    }
}

fn read_cstring(bytes: &[u8], at: &mut usize) -> Option<String> {
    let end = bytes.get(*at..)?.iter().position(|byte| *byte == 0)?;
    let text = String::from_utf8_lossy(&bytes[*at..*at + end]).into_owned();
    *at += end + 1;
    Some(text)
}

fn take<const N: usize>(bytes: &[u8], at: &mut usize) -> Option<[u8; N]> {
    let taken = bytes.get(*at..*at + N)?.try_into().ok()?;
    *at += N;
    Some(taken)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_keyvalues_are_read() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"\x00620\x00");
        bytes.extend_from_slice(b"\x01gamename\x00Portal 2\x00");
        bytes.extend_from_slice(b"\x00stats\x00\x001\x00");
        bytes.extend_from_slice(b"\x02type\x00");
        bytes.extend_from_slice(&4i32.to_le_bytes());
        bytes.extend_from_slice(b"\x08\x08\x08");
        let file = parse_binary(&bytes).unwrap();
        let app = file.block("620").unwrap();
        assert_eq!(app.text("gamename"), Some("Portal 2"));
        assert_eq!(
            app.block("stats").unwrap().block("1").unwrap().text("type"),
            Some("4")
        );
        assert_eq!(parse_binary(b"\x01broken"), None);
    }

    #[test]
    fn steams_files_are_read() {
        let text = r#"
            "AppState"
            {
                "appid"		"620"
                "name"		"Portal 2"
                // a comment
                "InstallDir"		"Portal 2"
                "UserConfig" { "language" "english" }
                "quoted" "say \"hi\"\\"
            }
        "#;
        let file = parse(text).unwrap();
        let app = file.block("appstate").unwrap();
        assert_eq!(app.text("AppId"), Some("620"));
        assert_eq!(app.text("installdir"), Some("Portal 2"));
        assert_eq!(
            app.block("userconfig").unwrap().text("language"),
            Some("english")
        );
        assert_eq!(app.text("quoted"), Some(r#"say "hi"\"#));
        assert_eq!(app.text("userconfig"), None);
    }

    #[test]
    fn broken_files_are_refused() {
        assert_eq!(parse(r#""a" { "b" "c" "#), None);
        assert_eq!(parse(r#""a" }"#), None);
    }
}
