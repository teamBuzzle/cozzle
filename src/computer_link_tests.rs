//! The setting and the line to the helper, against made-up helpers. No test starts one or changes a permission.

use std::sync::atomic::{AtomicBool, Ordering};

use super::*;

/// The line and the made-up system are one per process, so these tests take turns.
static TURN: Mutex<()> = Mutex::new(());

/// What macOS would hold: the permission of each helper.
#[derive(Default)]
pub struct Fake {
    pub allowed: Arc<Mutex<Vec<Mode>>>,
    /// macOS keeps what it was asked to take away.
    pub is_stuck: AtomicBool,
    pub leaks: AtomicBool,
    /// The host of the terminals does not say whether it has the permission.
    pub is_host_old: AtomicBool,
    pub started: Mutex<Vec<Mode>>,
    /// What the helpers were told, but for pings.
    pub heard: Arc<Mutex<Vec<Value>>>,
    /// The person at the helper's window says no.
    pub declines: AtomicBool,
    /// What macOS was asked to take away, and whether pictures too.
    pub resets: Mutex<Vec<(Mode, bool)>>,
    /// Runs once, right before the next helper answers: what the user does while cozzle looks.
    pub meanwhile: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Fake {
    pub fn with(allowed: &[Mode]) -> Arc<Self> {
        Arc::new(Self { allowed: Arc::new(Mutex::new(allowed.to_vec())), ..Self::default() })
    }

    pub fn ops(&self) -> Vec<String> {
        lock(&self.heard).iter().map(|h| h["command"].as_str().or(h["op"].as_str()).unwrap_or_default().to_owned()).collect()
    }
}

impl System for Fake {
    fn start(&self, mode: Mode) -> Result<Stream, String> {
        lock(&self.started).push(mode);
        let meanwhile = lock(&self.meanwhile).take();
        if let Some(act) = meanwhile {
            act();
        }
        let (here, there) = Stream::pair().unwrap();
        let (allowed, declines) = (lock(&self.allowed).contains(&mode), self.declines.load(Ordering::SeqCst));
        let (heard, given) = (self.heard.clone(), self.allowed.clone());
        std::thread::spawn(move || {
            let mut to = there.try_clone().unwrap();
            writeln!(to, "{}", json!({ "hello": { "mode": mode.name(), "allowed": allowed, "pictures": false } })).ok();
            for line in BufReader::new(there).lines().map_while(Result::ok) {
                let said: Value = serde_json::from_str(&line).unwrap();
                if said["op"] == "ping" {
                    continue;
                }
                lock(&heard).push(said.clone());
                // The person turns the switch on in System Settings.
                if said["op"] == "permit" {
                    lock(&given).push(mode);
                    writeln!(to, "{}", json!({ "hello": { "mode": mode.name(), "allowed": true, "pictures": false } })).ok();
                    continue;
                }
                // The person says no to the app: the end is the answer.
                if said["op"] == "open" && declines {
                    writeln!(to, "{}", json!({ "event": "ended", "why": "the user declined", "by_person": true, "stopped": false })).ok();
                    break;
                }
                let answer = match (said["op"].as_str(), said["command"].as_str()) {
                    (Some("open"), _) => json!({ "ok": { "id": "com.example.notes", "identity": "com.example.notes TEAM", "level": said["level"], "asked": mode == Mode::Ask || said["app"] == "New" } }),
                    // Waits for the person.
                    (_, Some("wait")) => continue,
                    (_, Some("draw")) => json!({ "ok": { "mark": 1, "result": "answered", "answer": "my secret" } }),
                    _ => json!({ "ok": {} }),
                };
                let mut answer = answer;
                answer["id"] = said["id"].clone();
                writeln!(to, "{answer}").ok();
                // The person presses Stop.
                if said["command"] == "stop" {
                    writeln!(to, "{}", json!({ "event": "ended", "why": "the user ended it", "by_person": true, "stopped": true })).ok();
                    break;
                }
            }
        });
        Ok(here)
    }
    fn reset(&self, mode: Mode, with_pictures: bool) {
        lock(&self.resets).push((mode, with_pictures));
        if !self.is_stuck.load(Ordering::SeqCst) {
            lock(&self.allowed).retain(|m| *m != mode);
        }
    }
    fn has_leak(&self) -> bool {
        self.leaks.load(Ordering::SeqCst)
    }
    fn is_host_unknown(&self) -> bool {
        self.is_host_old.load(Ordering::SeqCst)
    }
}

/// Puts `fake` in place of the system for one test, with a settings folder of its own.
pub struct InPlace(#[allow(dead_code)] MutexGuard<'static, ()>);

pub fn in_place(fake: &Arc<Fake>, limit: Mode) -> InPlace {
    let turn = lock(&TURN);
    end("a new test");
    *lock(&CHOSEN) = None;
    *lock(&HELD) = Stopped::default();
    *lock(&FAKE) = Some(fake.clone());
    let path = file();
    *lock(&TEST_FILE) = path;
    keep(file().as_deref(), limit, Mode::Off).unwrap();
    InPlace(turn)
}

impl Drop for InPlace {
    fn drop(&mut self) {
        end("the test is over");
        *lock(&FAKE) = None;
        *lock(&CHOSEN) = None;
        *lock(&HELD) = Stopped::default();
        if let Some(file) = file() {
            std::fs::remove_file(file).ok();
        }
        *lock(&TEST_FILE) = None;
    }
}

fn session(tab: usize) -> Session {
    Session { tab, agent: Some(("claude", 42)) }
}

type Records = Arc<Mutex<Vec<(String, Value)>>>;

fn recorder() -> (Records, Audit) {
    let records = Records::default();
    let into = records.clone();
    (records, Arc::new(move |event, detail| lock(&into).push((event.to_owned(), detail))))
}

fn ask_for(fake: &Arc<Fake>, policy: Mode, audit: Audit) -> Result<Value, String> {
    let (reply, answer) = smol::channel::unbounded();
    let request = json!({ "agent": "Claude Code", "app": "Notes", "level": "control", "reason": "Try" });
    open(&**fake, &move || policy, request, session(1), 1, audit, reply);
    answer.recv_blocking().expect("answered")
}

#[test]
fn off_means_off_whatever_is_missing_or_wrong() {
    let fake = Fake::with(&[]);
    let turn = in_place(&fake, Mode::Off);
    let path = file().unwrap();
    // The permission alone is not a choice, and a file alone gives no permission.
    for (allowed, text) in [
        (&[Mode::Ask, Mode::Bypass][..], None),
        (&[Mode::Bypass], Some("")),
        (&[Mode::Bypass], Some("not json")),
        (&[Mode::Ask], Some(r#"{"limit": true}"#)),
        (&[Mode::Ask], Some(r#"{"limit": "on"}"#)),
        (&[Mode::Ask, Mode::Bypass], Some(r#"{"limit": "off"}"#)),
        (&[], Some(r#"{"limit": "bypass"}"#)),
        (&[], Some(r#"{"limit": "ask", "seen": "bypass"}"#)),
        (&[Mode::Bypass], Some(r#"{"limit": "ask"}"#)),
    ] {
        *lock(&fake.allowed) = allowed.to_vec();
        match text {
            Some(text) => std::fs::write(&path, text).unwrap(),
            None => drop(std::fs::remove_file(&path)),
        }
        assert_eq!(look(&*fake, Mode::Bypass, Some(&path)).mode, Mode::Off, "{allowed:?} {text:?}");
        assert!(ask_for(&fake, Mode::Bypass, recorder().1).is_err(), "{allowed:?} {text:?}");
        assert!(in_use().is_none() && fake.ops().is_empty(), "nobody is asked and nothing runs");
    }
    drop(turn);
}

#[test]
fn the_mode_is_what_macos_holds_up_to_the_policy() {
    let fake = Fake::with(&[Mode::Bypass]);
    let _turn = in_place(&fake, Mode::Bypass);
    let path = file();
    assert_eq!(look(&*fake, Mode::Bypass, path.as_deref()).mode, Mode::Bypass);
    for policy in [Mode::Ask, Mode::Off] {
        assert_eq!(look(&*fake, policy, path.as_deref()).mode, Mode::Off, "a helper that does not ask is no helper that asks");
        assert!(ask_for(&fake, policy, recorder().1).is_err());
    }
    assert_eq!(ask_for(&fake, Mode::Off, recorder().1).unwrap_err(), BY_POLICY);
    assert!(look(&*fake, Mode::Off, path.as_deref()).problem().unwrap().contains("policy"));
    // Both at once: the one that asks counts.
    *lock(&fake.allowed) = vec![Mode::Bypass, Mode::Ask];
    assert_eq!(look(&*fake, Mode::Bypass, path.as_deref()).mode, Mode::Ask);
    lock(&fake.started).clear();
    let (records, audit) = recorder();
    ask_for(&fake, Mode::Bypass, audit).unwrap();
    assert_eq!(*lock(&fake.started), [Mode::Ask, Mode::Bypass]);
    assert_eq!(in_use().unwrap().1, Mode::Ask);
    assert_eq!(lock(&records)[0].1["decision"], "allowed");
    end("an old host");
    fake.is_host_old.store(true, Ordering::SeqCst);
    let found = look(&*fake, Mode::Bypass, path.as_deref());
    assert!(found.is_host_unknown && found.problem().is_none(), "told, but nothing is held up");
    ask_for(&fake, Mode::Bypass, recorder().1).unwrap();
    fake.leaks.store(true, Ordering::SeqCst);
    end("again");
    assert_eq!(ask_for(&fake, Mode::Bypass, recorder().1).unwrap_err(), LEAKS);
    assert_eq!(look(&*fake, Mode::Bypass, path.as_deref()).problem(), Some(LEAKS));
}

#[test]
fn turning_down_counts_also_when_macos_keeps_the_permission() {
    let fake = Fake::with(&[Mode::Bypass]);
    let _turn = in_place(&fake, Mode::Bypass);
    let path = file();
    ask_for(&fake, Mode::Bypass, recorder().1).unwrap();
    fake.is_stuck.store(true, Ordering::SeqCst);
    for lower in [Mode::Ask, Mode::Off] {
        choose(&*fake, lower, path.as_deref()).unwrap();
        assert!(in_use().is_none(), "what runs ends at once");
        let found = look(&*fake, Mode::Bypass, path.as_deref());
        assert_eq!((found.mode, found.chosen, found.is_stuck), (Mode::Off, lower, true));
        assert_eq!(found.problem(), Some(STUCK), "said loudly");
        assert_eq!(ask_for(&fake, Mode::Bypass, recorder().1).unwrap_err(), STUCK);
        // The helper that asks does not run either: with the other one still permitted, only the file would tell them apart.
        lock(&fake.allowed).push(Mode::Ask);
        assert_eq!(ask_for(&fake, Mode::Bypass, recorder().1).unwrap_err(), STUCK);
        lock(&fake.allowed).retain(|m| *m != Mode::Ask);
        // A program raises the file.
        std::fs::write(path.as_ref().unwrap(), r#"{"limit": "bypass", "seen": "bypass"}"#).unwrap();
        assert_eq!(look(&*fake, Mode::Bypass, path.as_deref()).mode, Mode::Off, "the choice in the window counts");
        assert_eq!(ask_for(&fake, Mode::Bypass, recorder().1).unwrap_err(), STUCK);
    }
    fake.is_stuck.store(false, Ordering::SeqCst);
    choose(&*fake, Mode::Off, path.as_deref()).unwrap();
    assert!(lock(&fake.allowed).is_empty() && !look(&*fake, Mode::Bypass, path.as_deref()).is_stuck);
    // Without a place to save it, taking the permission away is enough; when that fails too, the user hears of it.
    *lock(&fake.allowed) = vec![Mode::Bypass];
    let nowhere = Path::new("/dev/null/computer-use.json");
    choose(&*fake, Mode::Off, Some(nowhere)).unwrap();
    assert!(lock(&fake.allowed).is_empty());
    *lock(&fake.allowed) = vec![Mode::Bypass];
    fake.is_stuck.store(true, Ordering::SeqCst);
    assert!(choose(&*fake, Mode::Off, Some(nowhere)).is_err());
    assert!(choose(&*fake, Mode::Ask, Some(nowhere)).is_err());
}

#[test]
fn one_helper_at_most_keeps_the_permission() {
    let fake = Fake::with(&[Mode::Ask]);
    let _turn = in_place(&fake, Mode::Ask);
    let path = file();
    fake.is_stuck.store(true, Ordering::SeqCst);
    // Else taking the permission of the one that asks away would leave the one that does not.
    assert!(choose(&*fake, Mode::Bypass, path.as_deref()).is_err());
    assert_eq!(look(&*fake, Mode::Bypass, path.as_deref()).mode, Mode::Ask, "stays as it was");
    fake.is_stuck.store(false, Ordering::SeqCst);
    choose(&*fake, Mode::Bypass, path.as_deref()).unwrap();
    assert!(lock(&fake.allowed).is_empty());
    assert_eq!(look(&*fake, Mode::Bypass, path.as_deref()).mode, Mode::Off, "until the user turns the switch on in macOS");
}

#[test]
fn a_permission_that_macos_dropped_is_told() {
    let fake = Fake::with(&[Mode::Ask]);
    let _turn = in_place(&fake, Mode::Ask);
    let path = file();
    let before = look(&*fake, Mode::Bypass, path.as_deref());
    assert!(before.mode == Mode::Ask && !before.is_lost);
    lock(&fake.allowed).clear();
    let after = look(&*fake, Mode::Bypass, path.as_deref());
    assert!(after.mode == Mode::Off && after.is_lost);
    assert!(ask_for(&fake, Mode::Bypass, recorder().1).unwrap_err().contains("after an update"));
    // Never given is not lost.
    choose(&*fake, Mode::Ask, path.as_deref()).unwrap();
    assert!(!look(&*fake, Mode::Bypass, path.as_deref()).is_lost);
}

#[test]
fn only_the_confirmed_session_uses_the_line_and_the_log_has_no_content() {
    let fake = Fake::with(&[Mode::Ask]);
    let _turn = in_place(&fake, Mode::Ask);
    let send = |who: &Session, command: &str, args: Value| {
        let (reply, answer) = smol::channel::unbounded();
        run(who, command, &args, reply).map(|()| answer)
    };
    assert!(send(&session(1), "click", json!({})).is_err(), "before the confirmation");
    let (records, audit) = recorder();
    ask_for(&fake, Mode::Bypass, audit).unwrap();
    for other in [session(2), Session { tab: 1, agent: Some(("claude", 43)) }, Session { tab: 1, agent: None }] {
        assert!(send(&other, "click", json!({})).is_err(), "{other:?}");
    }
    assert!(ask_for(&fake, Mode::Bypass, recorder().1).is_err(), "one confirmation at a time");
    assert_eq!(fake.ops(), ["open"]);
    let typed = send(&session(1), "fill", json!({ "target": "e1", "text": "my secret" })).unwrap();
    assert_eq!(typed.recv_blocking().unwrap(), Ok(json!({})));
    let mark = send(&session(1), "draw", json!({ "shape": "box", "ask": "my secret?" })).unwrap();
    assert_eq!(mark.recv_blocking().unwrap().unwrap()["answer"], "my secret");
    // The wait goes on when somebody ends the confirmation.
    let waits = send(&session(1), "wait", json!({})).unwrap();
    end("the user changed the setting");
    assert_eq!(waits.recv_blocking().unwrap(), Err("the user changed the setting".to_owned()));
    let records = lock(&records).clone();
    let events: Vec<&str> = records.iter().map(|(event, _)| event.as_str()).collect();
    assert_eq!(events, ["computer.use", "computer.act", "mark.ask", "computer.act", "mark.end", "computer.end"]);
    assert_eq!(records[1].1, json!({ "app": "com.example.notes", "what": "fill", "ok": true }));
    assert!(!format!("{records:?}").contains("secret"));
}

#[test]
fn a_refusal_and_bypass_are_in_the_log() {
    let fake = Fake::with(&[Mode::Bypass]);
    let _turn = in_place(&fake, Mode::Bypass);
    let (records, audit) = recorder();
    ask_for(&fake, Mode::Bypass, audit).unwrap();
    assert_eq!(lock(&records)[0].1["decision"], "allowed_without_asking");
    end("again");
    release(file().as_deref());
    fake.declines.store(true, Ordering::SeqCst);
    let (records, audit) = recorder();
    assert!(ask_for(&fake, Mode::Bypass, audit).is_err());
    assert_eq!(lock(&records)[0].1["decision"], "refused");
    assert_eq!(lock(&records).len(), 1);
}

fn until_over() {
    while in_use().is_some() {
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn stop(who: &Session) {
    let (reply, _answer) = smol::channel::unbounded();
    run(who, "stop", &json!({}), reply).unwrap();
    until_over();
}

/// A new start of cozzle, whose memory is empty.
fn restart() {
    *lock(&HELD) = Stopped::default();
    *lock(&CHOSEN) = None;
}

#[test]
fn a_no_and_a_stop_last_until_the_user_allows_it_again() {
    let path = file();
    for (mode, declines) in [(Mode::Ask, true), (Mode::Ask, false), (Mode::Bypass, true), (Mode::Bypass, false)] {
        let fake = Fake::with(&[mode]);
        let turn = in_place(&fake, mode);
        fake.declines.store(declines, Ordering::SeqCst);
        let first = ask_for(&fake, mode, recorder().1);
        assert_eq!(first.is_err(), declines);
        if declines { until_over() } else { stop(&session(1)) }
        fake.declines.store(false, Ordering::SeqCst);
        let asked = fake.ops().len();
        for _ in 0..3 {
            assert_eq!(ask_for(&fake, mode, recorder().1).unwrap_err(), STOPPED);
        }
        // Another process, and another tab that the held one opened.
        for (who, root) in [(Session { tab: 1, agent: Some(("claude", 43)) }, 1), (session(5), 1)] {
            let (reply, answer) = smol::channel::unbounded();
            open(&*fake, &|| mode, json!({ "app": "Notes", "level": "see" }), who, root, recorder().1, reply);
            assert_eq!(answer.recv_blocking().unwrap().unwrap_err(), STOPPED);
        }
        assert_eq!(fake.ops().len(), asked, "nobody is asked again");
        assert!(look(&*fake, mode, path.as_deref()).is_stopped);
        let (reply, answer) = smol::channel::unbounded();
        open(&*fake, &|| mode, json!({ "app": "Notes", "level": "see" }), session(2), 2, recorder().1, reply);
        let other = answer.recv_blocking().unwrap();
        assert_eq!(other.is_err(), mode == Mode::Bypass && !declines, "without questions another tab would just go on after a stop");
        end("the next look");
        if mode == Mode::Ask {
            release(path.as_deref());
            assert!(!look(&*fake, mode, path.as_deref()).is_stopped);
            ask_for(&fake, mode, recorder().1).unwrap();
        }
        drop(turn);
    }
}

/// The answer to the first question about an app counts from then on, in this run of cozzle.
#[test]
fn an_app_the_user_allowed_once_is_told_to_the_next_helper() {
    let fake = Fake::with(&[Mode::Bypass]);
    let _turn = in_place(&fake, Mode::Bypass);
    lock(&KNOWN).clear();
    let known = |fake: &Fake| lock(&fake.heard).last().map(|h| h["known"].clone());
    ask_for(&fake, Mode::Bypass, recorder().1).unwrap();
    assert_eq!(known(&fake), Some(json!([])));
    assert!(lock(&KNOWN).is_empty(), "nobody was asked about that one");
    end("the next one");
    let (reply, answer) = smol::channel::unbounded();
    open(&*fake, &|| Mode::Bypass, json!({ "app": "New", "level": "see" }), session(1), 1, recorder().1, reply);
    answer.recv_blocking().unwrap().unwrap();
    end("the next one");
    ask_for(&fake, Mode::Bypass, recorder().1).unwrap();
    assert_eq!(known(&fake), Some(json!([{ "app": "com.example.notes TEAM", "level": "see" }])));
    // A stop and a change of the setting take it back.
    let again = || lock(&KNOWN).push(("com.example.notes TEAM".into(), "control".into()));
    stop(&session(1));
    assert!(lock(&KNOWN).is_empty(), "stopped");
    for mode in [Mode::Ask, Mode::Bypass, Mode::Off] {
        again();
        choose(&*fake, mode, file().as_deref()).unwrap();
        assert!(lock(&KNOWN).is_empty(), "{mode:?}");
    }
}

/// Which of the two a stop does is one constant, so this follows it.
#[test]
fn a_stop_without_questions_outlives_cozzle_and_its_file() {
    let fake = Fake::with(&[Mode::Bypass]);
    let _turn = in_place(&fake, Mode::Bypass);
    let path = file();
    ask_for(&fake, Mode::Bypass, recorder().1).unwrap();
    stop(&session(1));
    if !STOP_TAKES_PERMISSION {
        assert_eq!(*lock(&fake.allowed), [Mode::Bypass]);
        restart();
        ask_for(&fake, Mode::Bypass, recorder().1).unwrap();
        return;
    }
    assert!(lock(&fake.allowed).is_empty(), "macOS took the permission back");
    assert_eq!(*lock(&fake.resets), [(Mode::Bypass, false)], "going on takes one switch, not two");
    let found = look(&*fake, Mode::Bypass, path.as_deref());
    assert_eq!((found.problem(), found.is_lost, found.chosen), (Some(STOPPED), false, Mode::Bypass));
    restart();
    assert_eq!(ask_for(&fake, Mode::Bypass, recorder().1).unwrap_err(), STOPPED);
    // A program rewrites or deletes the file.
    for text in [Some(r#"{"limit": "bypass", "seen": "bypass", "stopped": false}"#), Some(r#"{"limit": "bypass"}"#), Some("?"), None] {
        restart();
        match text {
            Some(text) => std::fs::write(path.as_ref().unwrap(), text).unwrap(),
            None => std::fs::remove_file(path.as_ref().unwrap()).unwrap(),
        }
        assert!(ask_for(&fake, Mode::Bypass, recorder().1).is_err(), "{text:?}");
        assert_eq!(look(&*fake, Mode::Bypass, path.as_deref()).mode, Mode::Off, "{text:?}");
    }
    assert_eq!(fake.ops(), ["open", "stop"], "nothing reached a helper after the stop");
    // The user chooses again and turns the switch on.
    restart();
    choose(&*fake, Mode::Bypass, path.as_deref()).unwrap();
    lock(&fake.allowed).push(Mode::Bypass);
    restart();
    ask_for(&fake, Mode::Bypass, recorder().1).unwrap();
}

#[test]
fn a_permission_macos_kept_after_a_stop_stops_everything_and_is_taken_back_later() {
    if !STOP_TAKES_PERMISSION {
        return;
    }
    let fake = Fake::with(&[Mode::Bypass]);
    let _turn = in_place(&fake, Mode::Bypass);
    let path = file();
    ask_for(&fake, Mode::Bypass, recorder().1).unwrap();
    fake.is_stuck.store(true, Ordering::SeqCst);
    stop(&session(1));
    for _ in 0..2 {
        assert_eq!(ask_for(&fake, Mode::Bypass, recorder().1).unwrap_err(), STUCK);
        let found = look(&*fake, Mode::Bypass, path.as_deref());
        assert!(found.is_stuck && found.mode == Mode::Off && found.problem() == Some(STUCK));
        restart();
    }
    // Each look and each request tells macOS again.
    fake.is_stuck.store(false, Ordering::SeqCst);
    assert_eq!(ask_for(&fake, Mode::Bypass, recorder().1).unwrap_err(), STOPPED);
    assert!(lock(&fake.allowed).is_empty());
}

/// The helpers take a moment to answer. What the user or the organization does in it counts.
#[test]
fn a_change_between_the_check_and_the_start_counts() {
    type Act = fn(Arc<Fake>);
    let acts: [(&str, Act, &str); 4] = [
        ("a stop", |_| { let _line = lock(&LINE); lock(&HELD).roots.push(1); }, STOPPED),
        ("a lower choice", |fake| {
            // macOS is slow to take it away.
            fake.is_stuck.store(true, Ordering::SeqCst);
            choose(&*fake, Mode::Ask, file().as_deref()).unwrap();
        }, STUCK),
        ("off", |fake| choose(&*fake, Mode::Off, file().as_deref()).unwrap(), OFF),
        ("a policy", |_| POLICY.store(false, Ordering::SeqCst), BY_POLICY),
    ];
    static POLICY: AtomicBool = AtomicBool::new(true);
    for (what, act, why) in acts {
        POLICY.store(true, Ordering::SeqCst);
        let fake = Fake::with(&[Mode::Bypass]);
        let turn = in_place(&fake, Mode::Bypass);
        let its = fake.clone();
        *lock(&fake.meanwhile) = Some(Box::new(move || act(its)));
        let (reply, answer) = smol::channel::unbounded();
        let policy = || if POLICY.load(Ordering::SeqCst) { Mode::Bypass } else { Mode::Off };
        open(&*fake, &policy, json!({ "app": "Notes", "level": "see" }), session(1), 1, recorder().1, reply);
        assert_eq!(answer.recv_blocking().unwrap().unwrap_err(), why, "{what}");
        assert!(in_use().is_none() && fake.ops().is_empty(), "{what}");
        drop(turn);
    }
}

/// Many requests at once, and a stop somewhere among them: once it is held, none starts.
#[test]
fn no_request_slips_past_a_stop() {
    let fake = Fake::with(&[Mode::Bypass]);
    let _turn = in_place(&fake, Mode::Bypass);
    for _ in 0..20 {
        let threads: Vec<_> = (0..4).map(|_| {
            let fake = fake.clone();
            std::thread::spawn(move || ask_for(&fake, Mode::Bypass, recorder().1).is_ok())
        }).collect();
        let held = {
            let _line = lock(&LINE);
            lock(&HELD).is_all = true;
            lock(&fake.heard).len()
        };
        // At most the one that had its line before the stop, whose `open` may still be under way.
        let had_line = usize::from(in_use().is_some());
        let started = threads.into_iter().filter_map(|t| t.join().unwrap().then_some(())).count();
        assert!(started <= 1 && fake.ops().len() <= held + had_line, "{started}");
        end("the next round");
        *lock(&fake.allowed) = vec![Mode::Bypass];
        release(file().as_deref());
        // Without a stop the same request starts.
        ask_for(&fake, Mode::Bypass, recorder().1).unwrap();
        end("the next round");
    }
}

/// The agent says it is done at the moment the user presses Stop.
#[test]
fn a_stop_counts_after_the_line_was_given_back() {
    let fake = Fake::with(&[Mode::Ask]);
    let _turn = in_place(&fake, Mode::Ask);
    ask_for(&fake, Mode::Ask, recorder().1).unwrap();
    let (reply, _answer) = smol::channel::unbounded();
    run(&session(1), "stop", &json!({}), reply).unwrap();
    end("the agent is done");
    while !is_held(1, file().as_deref()) {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(ask_for(&fake, Mode::Ask, recorder().1).unwrap_err(), STOPPED);
}

#[test]
fn a_helper_that_reads_nothing_holds_up_one_beat_only() {
    /// Says hello and never reads.
    struct Deaf(Mutex<Vec<Stream>>);
    impl System for Deaf {
        fn start(&self, mode: Mode) -> Result<Stream, String> {
            let (here, mut there) = Stream::pair().unwrap();
            writeln!(there, "{}", json!({ "hello": { "mode": mode.name(), "allowed": mode == Mode::Ask } })).unwrap();
            here.set_write_timeout(Some(Duration::from_millis(20))).unwrap();
            lock(&self.0).push(there);
            Ok(here)
        }
        fn reset(&self, _: Mode, _: bool) {}
        fn has_leak(&self) -> bool {
            false
        }
    }
    let _turn = in_place(&Fake::with(&[]), Mode::Ask);
    let deaf = Deaf(Mutex::default());
    let (reply, answer) = smol::channel::unbounded();
    assert_eq!(open(&deaf, &|| Mode::Ask, json!({}), session(1), 1, recorder().1, reply), None);
    // Until the pipe is full.
    let mut beats = 0;
    while in_use().is_some() {
        beat();
        beats += 1;
        assert!(beats < 100_000);
    }
    assert!(answer.recv_blocking().unwrap().unwrap_err().contains("stopped answering"));
}

#[test]
fn a_command_nobody_waits_for_is_cancelled_once() {
    let fake = Fake::with(&[Mode::Ask]);
    let _turn = in_place(&fake, Mode::Ask);
    ask_for(&fake, Mode::Ask, recorder().1).unwrap();
    let (reply, answer) = smol::channel::unbounded();
    run(&session(1), "wait", &json!({}), reply).unwrap();
    beat();
    drop(answer);
    beat();
    beat();
    while fake.ops().len() < 3 {
        std::thread::sleep(Duration::from_millis(1));
    }
    let heard = lock(&fake.heard).clone();
    assert_eq!((heard[2]["op"].as_str(), &heard[2]["of"]), (Some("cancel"), &heard[1]["id"]));
    assert_eq!(heard.len(), 3);
}

#[test]
fn a_helper_that_says_another_mode_is_not_used() {
    struct Swapped(Arc<Fake>);
    impl System for Swapped {
        fn start(&self, mode: Mode) -> Result<Stream, String> {
            self.0.start(if mode == Mode::Ask { Mode::Bypass } else { Mode::Ask })
        }
        fn reset(&self, _: Mode, _: bool) {}
        fn has_leak(&self) -> bool {
            false
        }
    }
    let fake = Fake::with(&[Mode::Bypass]);
    let _turn = in_place(&fake, Mode::Ask);
    let found = look(&Swapped(fake.clone()), Mode::Bypass, file().as_deref());
    assert!(found.mode == Mode::Off && found.problem() == Some(SILENT), "a broken helper is told from a feature that is off");
    let (reply, answer) = smol::channel::unbounded();
    open(&Swapped(fake.clone()), &|| Mode::Bypass, json!({}), session(1), 1, recorder().1, reply);
    assert!(answer.recv_blocking().unwrap().is_err());
    assert!(in_use().is_none() && fake.ops().is_empty());
}
