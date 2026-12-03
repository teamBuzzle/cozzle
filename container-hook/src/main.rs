//! `cozzle-hook`: Claude Code runs it for each hook event inside a cozzle agent container. It sends the
//! event to the app over the tab's channel (`COZZLE_ADDR`, `COZZLE_TOKEN`) and prints nothing, so the
//! agent's work is never blocked or changed. A permission request waits while the app shows its card.

mod proto;

use std::io::{BufRead, BufReader, Read, Write};

/// Hook input larger than this is not sent.
const MAX_INPUT: u64 = 256 * 1024;
/// How many times a held permission request is asked again (the app holds each for 20 seconds).
const MAX_ROUNDS: u32 = 24 * 3600 / 20;

fn main() {
    let mut input = String::new();
    if std::io::stdin().take(MAX_INPUT + 1).read_to_string(&mut input).is_err()
        || input.len() as u64 > MAX_INPUT
    {
        return;
    }
    let (Ok(addr), Ok(token)) = (std::env::var("COZZLE_ADDR"), std::env::var("COZZLE_TOKEN")) else {
        return;
    };
    let line = proto::request_line(&token, &input);
    for _ in 0..MAX_ROUNDS {
        match send(&addr, &line) {
            Some(reply) if proto::waits(&reply) => continue,
            _ => return,
        }
    }
}

fn send(addr: &str, line: &str) -> Option<String> {
    match proto::parse_addr(addr) {
        proto::Addr::Unix(path) => exchange(std::os::unix::net::UnixStream::connect(path).ok()?, line),
        proto::Addr::Tcp(addr) => {
            let stream = std::net::TcpStream::connect(addr).ok()?;
            exchange(stream, line)
        }
    }
}

fn exchange<S: Read + Write>(mut stream: S, line: &str) -> Option<String> {
    stream.write_all(line.as_bytes()).ok()?;
    let mut reply = String::new();
    BufReader::new(stream).read_line(&mut reply).ok()?;
    Some(reply)
}
