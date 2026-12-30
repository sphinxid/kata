//! Splits HTML into tags and text. Takes anything, also what no browser would write.

pub(super) enum Token<'a> {
    Open(Tag),
    Close(String),
    Text(&'a str),
    /// Also the conditions that Word puts into its pages: `[if !supportLists]`.
    Comment(&'a str),
    /// What is in a `<style>`.
    Rules(&'a str),
}

pub(super) struct Tag {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub closed: bool,
}

impl Tag {
    pub fn get(&self, name: &str) -> Option<&str> {
        let mut all = self.attributes.iter();
        all.find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    pub fn has_class(&self, name: &str) -> bool {
        self.get("class")
            .is_some_and(|c| c.split_ascii_whitespace().any(|c| c == name))
    }
}

pub(super) struct Tokens<'a> {
    rest: &'a str,
}

impl<'a> Tokens<'a> {
    pub fn new(html: &'a str) -> Self {
        Self { rest: html }
    }

    /// Everything up to `at`; `skip` more bytes are left out.
    fn cut(&mut self, at: usize, skip: usize) -> &'a str {
        let (head, tail) = self.rest.split_at(at);
        self.rest = tail.get(skip..).unwrap_or("");
        head
    }

    fn until(&mut self, end: &str) -> &'a str {
        match self.rest.find(end) {
            Some(at) => self.cut(at, end.len()),
            None => self.cut(self.rest.len(), 0),
        }
    }

    /// The text of an element that has no tags in it.
    fn raw(&mut self, name: &str) -> &'a str {
        let bytes = self.rest.as_bytes();
        let end = (0..bytes.len()).find(|&i| {
            bytes[i..].starts_with(b"</")
                && bytes
                    .get(i + 2..i + 2 + name.len())
                    .is_some_and(|n| n.eq_ignore_ascii_case(name.as_bytes()))
        });
        let text = self.cut(end.unwrap_or(bytes.len()), 0);
        self.until(">");
        text
    }

    fn tag(&mut self) -> Tag {
        let bytes = self.rest.as_bytes();
        let stop = |b: &u8| b.is_ascii_whitespace() || matches!(b, b'>' | b'/');
        let end = bytes.iter().position(stop).unwrap_or(bytes.len());
        let mut tag = Tag {
            name: self.cut(end, 0).to_ascii_lowercase(),
            attributes: Vec::new(),
            closed: false,
        };
        loop {
            self.rest = self
                .rest
                .trim_start_matches(|c: char| c.is_ascii_whitespace());
            match self.rest.bytes().next() {
                None => return tag,
                Some(b'>') => {
                    self.cut(0, 1);
                    return tag;
                }
                Some(b'/') => {
                    self.cut(0, 1);
                    tag.closed = self.rest.starts_with('>');
                    continue;
                }
                _ => {}
            }
            let stop = |c: char| c.is_ascii_whitespace() || matches!(c, '>' | '/' | '=');
            let end = self.rest.find(stop).unwrap_or(self.rest.len());
            // A sign that begins no name is part of one.
            let end = if end == 0 { 1 } else { end };
            let name = self.cut(end, 0).to_ascii_lowercase();
            self.rest = self
                .rest
                .trim_start_matches(|c: char| c.is_ascii_whitespace());
            let mut value = String::new();
            if self.rest.starts_with('=') {
                self.cut(0, 1);
                self.rest = self
                    .rest
                    .trim_start_matches(|c: char| c.is_ascii_whitespace());
                let text = match self.rest.bytes().next() {
                    Some(b'"') => {
                        self.cut(0, 1);
                        self.until("\"")
                    }
                    Some(b'\'') => {
                        self.cut(0, 1);
                        self.until("'")
                    }
                    _ => {
                        let stop = |c: char| c.is_ascii_whitespace() || c == '>';
                        let end = self.rest.find(stop).unwrap_or(self.rest.len());
                        self.cut(end, 0)
                    }
                };
                value = decode(text);
            }
            tag.attributes.push((name, value));
        }
    }
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        if self.rest.is_empty() {
            return None;
        }
        let Some(after) = self.rest.strip_prefix('<') else {
            let end = self.rest.find('<').unwrap_or(self.rest.len());
            return Some(Token::Text(self.cut(end, 0)));
        };
        if after.starts_with("!--") {
            self.cut(0, 4);
            return Some(Token::Comment(self.until("-->")));
        }
        match after.bytes().next() {
            Some(b'!' | b'?') => {
                self.cut(0, 2);
                Some(Token::Comment(self.until(">")))
            }
            Some(b'/') => {
                self.cut(0, 2);
                let name = self.until(">");
                let name = name.split_ascii_whitespace().next().unwrap_or("");
                Some(Token::Close(name.to_ascii_lowercase()))
            }
            Some(b) if b.is_ascii_alphabetic() => {
                self.cut(0, 1);
                let tag = self.tag();
                Some(match tag.name.as_str() {
                    "style" => Token::Rules(self.raw("style")),
                    "script" | "title" | "textarea" | "noscript" | "template" | "svg" => {
                        if !tag.closed {
                            self.raw(&tag.name);
                        }
                        Token::Comment("")
                    }
                    _ => Token::Open(tag),
                })
            }
            _ => Some(Token::Text(self.cut(1, 0))),
        }
    }
}

const NAMES: &[(&str, &str)] = &[
    ("amp", "&"),
    ("lt", "<"),
    ("gt", ">"),
    ("quot", "\""),
    ("apos", "'"),
    ("nbsp", "\u{a0}"),
    ("ensp", "\u{2002}"),
    ("emsp", "\u{2003}"),
    ("thinsp", "\u{2009}"),
    ("shy", "\u{ad}"),
    ("ndash", "–"),
    ("mdash", "—"),
    ("lsquo", "‘"),
    ("rsquo", "’"),
    ("sbquo", "‚"),
    ("ldquo", "“"),
    ("rdquo", "”"),
    ("bdquo", "„"),
    ("laquo", "«"),
    ("raquo", "»"),
    ("lsaquo", "‹"),
    ("rsaquo", "›"),
    ("hellip", "…"),
    ("bull", "•"),
    ("middot", "·"),
    ("copy", "©"),
    ("reg", "®"),
    ("trade", "™"),
    ("deg", "°"),
    ("plusmn", "±"),
    ("times", "×"),
    ("divide", "÷"),
    ("minus", "−"),
    ("frac12", "½"),
    ("frac14", "¼"),
    ("frac34", "¾"),
    ("sup1", "¹"),
    ("sup2", "²"),
    ("sup3", "³"),
    ("micro", "µ"),
    ("para", "¶"),
    ("sect", "§"),
    ("dagger", "†"),
    ("Dagger", "‡"),
    ("permil", "‰"),
    ("euro", "€"),
    ("pound", "£"),
    ("yen", "¥"),
    ("cent", "¢"),
    ("larr", "←"),
    ("uarr", "↑"),
    ("rarr", "→"),
    ("darr", "↓"),
    ("harr", "↔"),
    ("rArr", "⇒"),
    ("le", "≤"),
    ("ge", "≥"),
    ("ne", "≠"),
    ("asymp", "≈"),
    ("infin", "∞"),
    ("sum", "∑"),
    ("radic", "√"),
    ("alpha", "α"),
    ("beta", "β"),
    ("gamma", "γ"),
    ("delta", "δ"),
    ("Delta", "Δ"),
    ("lambda", "λ"),
    ("mu", "μ"),
    ("pi", "π"),
    ("sigma", "σ"),
    ("Omega", "Ω"),
    ("omega", "ω"),
    ("zwnj", "\u{200c}"),
    ("zwj", "\u{200d}"),
    ("iexcl", "¡"),
    ("iquest", "¿"),
];

/// Letters with a mark: `eacute`, `Uuml`.
const MARKS: &[(&str, char)] = &[
    ("grave", 'g'),
    ("acute", 'a'),
    ("circ", 'c'),
    ("tilde", 't'),
    ("uml", 'u'),
    ("ring", 'r'),
    ("cedil", 'L'),
    ("caron", 'v'),
];

const MARKED: &str = "ÀÁÂÃÄÅÇÈÉÊËÌÍÎÏÑÒÓÔÕÖÙÚÛÜÝàáâãäåçèéêëìíîïñòóôõöùúûüýÿŠšŽžČčŘřĚě";
const PLAIN: &str = "AAAAAACEEEEIIIINOOOOOUUUUYaaaaaaceeeeiiiinooooouuuuyySsZzCcRrEe";
const WHICH: &str = "gacturLgacugacutgactugacuagacturLgacugacutgactugacuauvvvvvvvvvv";

fn named(name: &str) -> Option<String> {
    if let Some((_, text)) = NAMES.iter().find(|(n, _)| *n == name) {
        return Some((*text).to_string());
    }
    let special = [
        ("szlig", "ß"),
        ("oslash", "ø"),
        ("Oslash", "Ø"),
        ("aelig", "æ"),
        ("AElig", "Æ"),
        ("oelig", "œ"),
        ("OElig", "Œ"),
        ("eth", "ð"),
        ("ETH", "Ð"),
        ("thorn", "þ"),
        ("THORN", "Þ"),
        ("ordf", "ª"),
        ("ordm", "º"),
        ("inodot", "ı"),
    ];
    if let Some((_, text)) = special.iter().find(|(n, _)| *n == name) {
        return Some((*text).to_string());
    }
    let letter = name.chars().next().filter(char::is_ascii_alphabetic)?;
    let (_, code) = MARKS.iter().find(|(n, _)| *n == &name[1..])?;
    let all = MARKED.chars().zip(PLAIN.chars().zip(WHICH.chars()));
    let mut fitting = all.filter(|(_, (plain, which))| *plain == letter && which == code);
    fitting.next().map(|(c, _)| c.to_string())
}

/// Text with `&amp;` and the like replaced.
pub(super) fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at + 1..];
        let end = rest
            .bytes()
            .position(|b| !(b.is_ascii_alphanumeric() || b == b'#'))
            .unwrap_or(rest.len());
        let name = &rest[..end];
        let found = match name.strip_prefix('#') {
            Some(number) => {
                let code = match number.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16),
                    None => number.parse(),
                };
                let sign = code.ok().and_then(char::from_u32);
                sign.filter(|c| *c != '\0').map(String::from)
            }
            // `&copy=1` in an address is not a sign.
            None if rest[end..].starts_with(';') => named(name),
            None => None,
        };
        match found {
            Some(sign) => {
                out.push_str(&sign);
                rest = &rest[end..];
                rest = rest.strip_prefix(';').unwrap_or(rest);
            }
            None => out.push('&'),
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signs_are_decoded() {
        assert_eq!(decode("a &amp; b &#233;&#x2014;"), "a & b é—");
        assert_eq!(decode("&eacute;&Uuml;&ntilde;&Aring;"), "éÜñÅ");
        assert_eq!(decode("&ccedil;&otilde;&yacute;&scaron;"), "çõýš");
        assert_eq!(decode("?a=1&copy=2 & &bogus; &"), "?a=1&copy=2 & &bogus; &");
        assert_eq!(MARKED.chars().count(), PLAIN.chars().count());
        assert_eq!(MARKED.chars().count(), WHICH.chars().count());
    }

    #[test]
    fn attributes_may_hold_anything() {
        let html = "<a href='x>y' title=\"a &quot;b&quot;\" data-x disabled>";
        let Some(Token::Open(tag)) = Tokens::new(html).next() else {
            panic!("no tag");
        };
        assert_eq!(tag.get("href"), Some("x>y"));
        assert_eq!(tag.get("title"), Some("a \"b\""));
        assert_eq!(tag.get("disabled"), Some(""));
    }
}
