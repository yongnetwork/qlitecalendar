//! 够用的 JSON 解析。只有两个小接口，不值得为此引入 serde。
//! 输入来自网络，任何内容都不能导致崩溃或栈溢出。

const MAX_DEPTH: u32 = 32;

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    Array(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    pub fn parse(text: &str) -> Option<Json> {
        let mut p = Parser { bytes: text.as_bytes(), text, at: 0 };
        let value = p.value(0)?;
        p.space();
        (p.at == p.bytes.len()).then_some(value)
    }

    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Object(items) => items.iter().find(|i| i.0 == key).map(|i| &i.1),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Text(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Json]> {
        match self {
            Json::Array(a) => Some(a),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i32> {
        match self {
            Json::Number(n) if n.fract() == 0.0 && n.abs() < 2e9 => Some(*n as i32),
            _ => None,
        }
    }
}

struct Parser<'a> {
    bytes: &'a [u8],
    text: &'a str,
    at: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\r' | b'\n')) {
            self.at += 1;
        }
    }

    fn eat(&mut self, c: u8) -> Option<()> {
        (self.peek()? == c).then(|| self.at += 1)
    }

    fn word(&mut self, word: &str, value: Json) -> Option<Json> {
        let rest = self.bytes.get(self.at..)?;
        rest.starts_with(word.as_bytes()).then(|| {
            self.at += word.len();
            value
        })
    }

    fn value(&mut self, depth: u32) -> Option<Json> {
        if depth > MAX_DEPTH {
            return None;
        }
        self.space();
        match self.peek()? {
            b'n' => self.word("null", Json::Null),
            b't' => self.word("true", Json::Bool(true)),
            b'f' => self.word("false", Json::Bool(false)),
            b'"' => self.string().map(Json::Text),
            b'[' => {
                let mut items = Vec::new();
                self.list(b'[', b']', |p| {
                    items.push(p.value(depth + 1)?);
                    Some(())
                })?;
                Some(Json::Array(items))
            }
            b'{' => {
                let mut items = Vec::new();
                self.list(b'{', b'}', |p| {
                    p.space();
                    let key = p.string()?;
                    p.space();
                    p.eat(b':')?;
                    items.push((key, p.value(depth + 1)?));
                    Some(())
                })?;
                Some(Json::Object(items))
            }
            _ => self.number(),
        }
    }

    /// 逗号分隔的一组，不允许结尾多一个逗号
    fn list(
        &mut self,
        open: u8,
        close: u8,
        mut item: impl FnMut(&mut Self) -> Option<()>,
    ) -> Option<()> {
        self.eat(open)?;
        self.space();
        if self.eat(close).is_some() {
            return Some(());
        }
        loop {
            item(self)?;
            self.space();
            if self.eat(b',').is_none() {
                return self.eat(close);
            }
        }
    }

    fn number(&mut self) -> Option<Json> {
        let start = self.at;
        while matches!(self.peek(), Some(b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')) {
            self.at += 1;
        }
        let n: f64 = self.text.get(start..self.at)?.parse().ok()?;
        n.is_finite().then_some(Json::Number(n))
    }

    fn hex4(&mut self) -> Option<u32> {
        let digits = self.text.get(self.at..self.at + 4)?;
        if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        self.at += 4;
        u32::from_str_radix(digits, 16).ok()
    }

    fn string(&mut self) -> Option<String> {
        self.eat(b'"')?;
        let mut out = String::new();
        loop {
            let start = self.at;
            while !matches!(self.peek()?, b'"' | b'\\' | 0..=0x1F) {
                self.at += 1;
            }
            out.push_str(self.text.get(start..self.at)?);
            if self.eat(b'"').is_some() {
                return Some(out);
            }
            self.eat(b'\\')?;
            let c = self.peek()?;
            self.at += 1;
            out.push(match c {
                b'"' | b'\\' | b'/' => c as char,
                b'b' => '\u{8}',
                b'f' => '\u{C}',
                b'n' => '\n',
                b'r' => '\r',
                b't' => '\t',
                b'u' => {
                    let high = self.hex4()?;
                    if (0xD800..0xDC00).contains(&high) {
                        // 代理对：后面必须紧跟低半部分
                        self.eat(b'\\')?;
                        self.eat(b'u')?;
                        let low = self.hex4()?;
                        let low = low.checked_sub(0xDC00).filter(|l| *l < 0x400)?;
                        char::from_u32(0x10000 + ((high - 0xD800) << 10) + low)?
                    } else {
                        char::from_u32(high)?
                    }
                }
                _ => return None,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values() {
        let j = Json::parse(
            " {\"a\": [1, -2.5, 1e3], \"b\":true,\"c\":null, \"d\":\"中\\u4e2d\\ud83d\\ude00\\n\\\"\"} ",
        )
        .unwrap();
        assert_eq!(j.get("a").unwrap().as_array().unwrap()[2].as_int(), Some(1000));
        assert_eq!(j.get("a").unwrap().as_array().unwrap()[1].as_int(), None);
        assert_eq!(j.get("b").unwrap().as_bool(), Some(true));
        assert_eq!(j.get("c"), Some(&Json::Null));
        assert_eq!(j.get("d").unwrap().as_str(), Some("中中😀\n\""));
        assert_eq!(Json::parse("[]"), Some(Json::Array(vec![])));
        assert_eq!(Json::parse("{}"), Some(Json::Object(vec![])));
    }

    #[test]
    fn malformed_input_is_rejected() {
        for bad in [
            "",
            " ",
            "{",
            "[",
            "\"",
            "[1,]",
            "{\"a\":1,}",
            "{a:1}",
            "[1 2]",
            "tru",
            "nul",
            "01x",
            "1 2",
            "\"\\x\"",
            "\"\\u12\"",
            "\"\\u12g4\"",
            "\"\\ud800\"",
            "\"\\ud800\\u0041\"",
            "\"\\udc00\"",
            "\"a\nb\"",
            "-",
            "1e999",
            "{\"a\"}",
            "[,]",
            "\u{FEFF}{}",
            "\"\\u+123\"",
        ] {
            assert_eq!(Json::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn deep_nesting_does_not_overflow_the_stack() {
        for (open, close) in [("[", "]"), ("{\"a\":", "}")] {
            let text = open.repeat(100_000) + "1" + &close.repeat(100_000);
            assert_eq!(Json::parse(&text), None);
        }
        assert!(Json::parse(&("[".repeat(30) + &"]".repeat(30))).is_some());
    }

    // 把合法内容随机截断、改字节，任何结果都行，只要不崩溃
    #[test]
    fn fuzz() {
        let base = "{\"year\":2027,\"days\":[{\"date\":\"2027-01-01\",\"name\":\"元旦\\u8282\",\"work\":false}]}";
        let mut seed = 99u32;
        let mut rnd = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as usize % n
        };
        for _ in 0..50_000 {
            let mut b = base.as_bytes().to_vec();
            for _ in 0..1 + rnd(4) {
                let i = rnd(b.len());
                b[i] = b"{}[]\",:\\u0129eE-+. \ntfn\xE4\xFF"[rnd(25)];
            }
            b.truncate(rnd(b.len() + 1));
            let _ = Json::parse(&String::from_utf8_lossy(&b));
        }
    }
}
