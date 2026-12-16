//! Debugger: a Debug Adapter Protocol client for debugpy (Python) and lldb-dap (C, C++, Rust, Swift).

pub mod breakpoints;
pub mod client;
pub mod config;
pub mod session;

/// Live sessions against the real adapters. Each skips when its adapter is not installed.
#[cfg(all(test, unix))]
mod live_tests {
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use super::breakpoints::Breakpoints;
    use super::config::{self, Adapter, Launch, Target};
    use super::session::{Control, Phase, Session};

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cozzle-dap-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
    }

    fn until(session: &Session, what: &str, done: impl Fn(&super::session::State) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while !done(&session.state()) {
            let state = session.state();
            assert!(
                Instant::now() < deadline && state.error.is_none(),
                "{what}: {:?} {:?} {:?}",
                state.phase,
                state.error,
                state.console
            );
            drop(state);
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Stops at the breakpoint, reads the stack, variables and a watch, evaluates, steps, then runs to
    /// the end and checks the program's output.
    fn run(adapter: Adapter, dir: &Path, source: &Path, program: &str, line: u32, var: &str) {
        let Some(command) = config::adapter_command(adapter, None) else {
            eprintln!("skipped: no {} adapter", adapter.id());
            return;
        };
        let launch = Launch {
            name: "test".into(),
            adapter,
            target: Target::Launch {
                program: program.into(),
                args: vec!["7".into()],
                cwd: dir.to_string_lossy().into_owned(),
                env: Default::default(),
                stop_on_entry: false,
            },
        };
        let breakpoints = Arc::new(Mutex::new(Breakpoints::default()));
        breakpoints.lock().unwrap().toggle(source, line);
        let path = std::env::var("PATH").unwrap_or_default();
        let session = Session::start(
            &command,
            &config::neutral_dir(),
            &path,
            &launch,
            breakpoints.clone(),
            vec![var.to_owned()],
            Arc::new(|| {}),
        )
        .unwrap();
        until(&session, "stop", |s| s.phase == Phase::Stopped && !s.scopes.is_empty());
        until(&session, "locals", |s| s.scopes.first().is_some_and(|f| s.children.contains_key(&f.reference)));
        until(&session, "watch", |s| s.watches.first().is_some_and(|w| w.1.is_some()));
        {
            let state = session.state();
            let top = state.top().unwrap();
            assert_eq!((top.path.as_deref(), top.line), (Some(source), line), "{:?}", state.frames);
            let locals = &state.children[&state.scopes[0].reference];
            assert!(locals.iter().any(|v| v.name == var && v.value.contains('7')), "{locals:?}");
            assert!(matches!(&state.watches[0].1, Some(Ok(v)) if v.as_str().unwrap().contains('7')));
        }
        assert!(session.evaluate(&format!("{var} * 2"), "repl").unwrap().as_str().unwrap().contains("14"));
        assert_eq!(session.status_json()["state"], "stopped");
        assert!(!breakpoints.lock().unwrap().get(source, line).unwrap().unverified);
        session.control(Control::StepOver);
        until(&session, "step", |s| s.stops >= 2 && s.phase == Phase::Stopped);
        session.control(Control::Continue);
        until(&session, "end", |s| s.phase == Phase::Ended);
        let state = session.state();
        assert!(state.console.iter().any(|(_, l)| l.contains("total 14")), "{:?}", state.console);
    }

    #[test]
    fn debugpy_session() {
        let dir = temp("py");
        let source = dir.join("main.py");
        std::fs::write(
            &source,
            "import sys\n\ndef twice(n):\n    doubled = n * 2\n    return doubled\n\nn = int(sys.argv[1])\nprint('total', twice(n))\n",
        )
        .unwrap();
        run(Adapter::Python, &dir, &source, source.to_str().unwrap(), 3, "n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn lldb_session() {
        let dir = temp("c");
        let source = dir.join("main.c");
        std::fs::write(
            &source,
            "#include <stdio.h>\n#include <stdlib.h>\n\nint twice(int n) {\n    int doubled = n * 2;\n    return doubled;\n}\n\nint main(int argc, char **argv) {\n    int n = atoi(argv[1]);\n    printf(\"total %d\\n\", twice(n));\n    return 0;\n}\n",
        )
        .unwrap();
        let program = dir.join("main");
        let built = std::process::Command::new("cc")
            .args(["-g", "-O0", "-o"])
            .arg(&program)
            .arg(&source)
            .status();
        if !built.is_ok_and(|s| s.success()) {
            eprintln!("skipped: no C compiler");
            return;
        }
        run(Adapter::Lldb, &dir, &source, program.to_str().unwrap(), 4, "n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
