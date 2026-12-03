// The wire format between the container hook forwarder and the app: one JSON line each way.
// The app's own test suite includes this file, so both sides are checked together.

/// A JSON string literal.
pub fn json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The request line: the token comes first, as the app reads it before anything else.
pub fn request_line(token: &str, input: &str) -> String {
    format!(
        "{{\"token\":{},\"args\":[\"hook\",{}]}}\n",
        json_string(token),
        json_string(input)
    )
}

/// The app holds a permission request and answers "wait" until the user decides; ask again then.
pub fn waits(reply: &str) -> bool {
    reply.contains("\"answer\":\"wait\"")
}

/// `unix:<path>` or `host:port`.
#[derive(Debug, PartialEq, Eq)]
pub enum Addr<'a> {
    Unix(&'a str),
    Tcp(&'a str),
}

pub fn parse_addr(addr: &str) -> Addr<'_> {
    match addr.strip_prefix("unix:") {
        Some(path) => Addr::Unix(path),
        None => Addr::Tcp(addr),
    }
}
