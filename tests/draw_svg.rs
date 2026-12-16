//! The process that draws SVG files (`src/media_svg.rs`): it draws, and it gives up on hostile files.

#![allow(clippy::disallowed_methods)] // see clippy.toml

use std::io::Write as _;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn svg(body: &str) -> String {
    format!("<svg xmlns='http://www.w3.org/2000/svg' width='200' height='100'>{body}</svg>")
}

fn start(text: &str, out: Stdio) -> Child {
    // nextest sets the variable at run time to where it unpacked an archive built on another machine.
    let app = std::env::var_os("CARGO_BIN_EXE_cozzle").unwrap_or_else(|| env!("CARGO_BIN_EXE_cozzle").into());
    let mut child = Command::new(app)
        .arg("draw-svg")
        .stdin(Stdio::piped())
        .stdout(out)
        .stderr(Stdio::null())
        .spawn()
        .expect("the app starts");
    // It may give up before it has read everything.
    let _ = child.stdin.take().expect("piped").write_all(text.as_bytes());
    child
}

#[test]
fn it_draws_and_tells_what_is_no_svg() {
    let out = start(&svg("<rect width='200' height='100' fill='red'/>"), Stdio::piped()).wait_with_output().expect("it ends");
    assert!(out.status.success());
    assert_eq!(out.stdout.len(), 16 + 1024 * 512 * 4);
    assert_eq!(out.stdout[16..20], [0, 0, 255, 255]);
    let out = start("not a drawing", Stdio::null()).wait_with_output().expect("it ends");
    assert_eq!(out.status.code(), Some(1));
}

/// Each file asks for far more than the limits in another way. All must end by themselves, and none may
/// count as a crash of the app.
#[test]
fn it_gives_up_on_files_that_ask_for_too_much() {
    let chain = |tag: &str, count: usize, link: &dyn Fn(usize) -> String| -> String {
        (0..count).map(|n| format!("<{tag} id='a{n}'>{}</{tag}>", link(n + 1))).collect()
    };
    let wide = "<rect x='-9000' y='-9000' width='20000' height='20000'/>";
    let masks = chain("mask", 300, &|n| format!("<g mask='url(#a{n})' opacity='.5'>{wide}</g>"));
    let clips = chain("clipPath", 300, &|n| format!("<rect width='200' height='100' clip-path='url(#a{n})'/>"));
    let doubling = chain("g", 40, &|n| format!("<use href='#a{n}'/><use href='#a{n}'/><rect width='9' height='9'/>"));
    let deep = chain("g", 200_000, &|n| format!("<use href='#a{n}'/>"));
    let huge = "<pattern id='p' width='90000' height='90000' patternUnits='userSpaceOnUse'><rect width='9' height='9'/></pattern>";
    let hostile = [
        ("masks in masks", format!("{masks}<g mask='url(#a0)'>{wide}</g>")),
        ("clips in clips", format!("{clips}<g clip-path='url(#a0)'>{wide}</g>")),
        ("elements that double", format!("{doubling}<use href='#a0'/>")),
        ("a chain deeper than the stack", format!("{deep}<use href='#a0'/>")),
        (
            "a filter that draws doubling elements",
            format!("{doubling}<filter id='f'><feImage href='#a0'/></filter><rect width='9' height='9' filter='url(#f)'/>"),
        ),
        (
            "a huge pattern in a mask of a scaled group",
            format!(
                "{huge}<mask id='m'><rect width='200' height='100' fill='url(#p)'/></mask>\
                 <g transform='scale(50)'><rect width='9' height='9' mask='url(#m)'/></g>"
            ),
        ),
    ];
    for (name, body) in hostile {
        let started = Instant::now();
        let mut child = start(&svg(&body), Stdio::null());
        let status = loop {
            match child.try_wait().expect("a child process") {
                Some(status) => break Some(status),
                None if started.elapsed() > Duration::from_secs(60) => break None,
                None => std::thread::sleep(Duration::from_millis(5)),
            }
        };
        let _ = child.kill();
        let _ = child.wait();
        println!("{name}: {status:?} after {:?}", started.elapsed());
        let code = status.unwrap_or_else(|| panic!("{name}: still drawing")).code();
        // Windows has its own code for a full stack.
        assert!(code == Some(2) || cfg!(windows) && code != Some(0), "{name}: {code:?}");
    }
}
