//! Computer use on Linux against a real window: `scripts/computer-linux-app.py`, started by `scripts/check-computer-linux.sh`
//! on a display, a session bus and a lock screen of the test. They run one at a time, in that script only.

use std::process::{Child, Command, Stdio};

use serde_json::{Value, json};

use super::super::engine::{Engine, Open, Person, Question, Said};
use super::super::linux_session::fit;
use super::super::rules::{Level, Traits, check};
use super::*;

const LIMIT: Duration = Duration::from_secs(60);

#[test]
fn roles_say_what_they_are_and_a_password_field_wins() {
    assert_eq!(role_of(40), ("password field", true));
    assert_eq!((role_of(43), role_of(7), role_of(79)), (("button", true), ("checkbox", true), ("text field", true)));
    assert_eq!(role_of(9999), ("group", false));
}

#[test]
fn the_clock_goes_on() {
    let first = since_boot();
    assert!(first > Duration::ZERO && since_boot() >= first);
}

#[test]
fn only_an_open_lock_screen_says_that_somebody_is_there() {
    assert!(!is_away(Some(false), Some(false)) && !is_away(None, Some(false)));
    assert!(is_away(Some(false), None), "the login service alone does not know");
    assert!(is_away(None, None));
    assert!(is_away(Some(true), Some(false)) && is_away(Some(false), Some(true)) && is_away(None, Some(true)));
}

/// The test app. Python runs it, so nothing says which app it is: the tests of what an app offers say so themselves.
struct TestApp {
    child: Child,
    log: std::path::PathBuf,
}

impl TestApp {
    fn start(name: &str) -> Self {
        let log = std::env::temp_dir().join(format!("cozzle-test-app-{}-{name}.log", std::process::id()));
        let out = std::fs::File::create(&log).unwrap();
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/scripts/computer-linux-app.py");
        let child = Command::new("/usr/bin/python3").arg(script).stdout(out).stdin(Stdio::null()).spawn().unwrap();
        Self { child, log }
    }

    fn pid(&self) -> i32 {
        self.child.id().cast_signed()
    }

    /// What the app says happened to it.
    fn said(&self) -> String {
        std::fs::read_to_string(&self.log).unwrap()
    }

    fn says(&self, what: &str) {
        wait_for(what, || self.said().lines().any(|line| line == what));
    }
}

impl Drop for TestApp {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
        std::fs::remove_file(&self.log).ok();
    }
}

fn wait_for(what: &str, mut is_so: impl FnMut() -> bool) {
    let until = Instant::now() + LIMIT;
    while !is_so() {
        assert!(Instant::now() < until, "never: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn desktop() -> LinuxDesktop {
    LinuxDesktop::new(fit().map(|()| None).expect("a desktop that is fit")).expect("an accessibility bus")
}

/// The desktop with the test app as one that nothing speaks against.
struct Trusting {
    desktop: LinuxDesktop,
    app: App,
}

impl Trusting {
    fn new(app: &TestApp) -> Self {
        let desktop = desktop();
        let started = identity::started(app.pid()).unwrap();
        let traits = Traits { is_identified: true, ..Traits::default() };
        let app = App { pid: app.pid(), started, id: "test-app".into(), name: "Test App".into(), traits };
        wait_for("the window", || desktop.tops(&app).iter().any(|(_, kind)| kind.name == "cozzle test app"));
        Self { desktop, app }
    }
}

impl Desktop for Trusting {
    fn now(&self) -> Instant {
        self.desktop.now()
    }
    fn find(&self, _: &str) -> Result<App, String> {
        Ok(self.app.clone())
    }
    fn is_same(&self, app: &App) -> bool {
        identity::started(app.pid) == Some(app.started)
    }
    fn runs_terminal(&self, app: &App) -> bool {
        self.desktop.runs_terminal(app)
    }
    fn is_away(&self) -> bool {
        self.desktop.is_away()
    }
    /// Nobody touches this computer, but the display counts from its start.
    fn is_in_use(&self, _: &App) -> bool {
        false
    }
    fn windows(&self, app: &App) -> Vec<Window> {
        self.desktop.windows(app)
    }
    fn has_window(&self, app: &App, window: u32) -> bool {
        self.desktop.has_window(app, window)
    }
    fn tree(&mut self, app: &App, limit: usize) -> Tree {
        self.desktop.tree(app, limit)
    }
    fn node(&self, app: &App, id: NodeId) -> Option<Node> {
        self.desktop.node(app, id)
    }
    fn menus(&mut self, app: &App) -> Vec<Entry> {
        self.desktop.menus(app)
    }
    fn perform(&mut self, app: &App, id: NodeId, action: &str) -> Result<(), String> {
        self.desktop.perform(app, id, action)
    }
    fn focus(&mut self, app: &App, id: NodeId) -> Result<(), String> {
        self.desktop.focus(app, id)
    }
    fn set_text(&mut self, app: &App, id: NodeId, text: &str) -> Result<(), String> {
        self.desktop.set_text(app, id, text)
    }
    fn insert_text(&mut self, app: &App, id: NodeId, text: &str) -> Result<(), String> {
        self.desktop.insert_text(app, id, text)
    }
    fn picture(&mut self, app: &App, window: u32) -> Result<String, String> {
        self.desktop.picture(app, window)
    }
}

/// Says yes and counts.
#[derive(Default)]
struct Yes(RefCell<Vec<Question>>);

impl Person for Yes {
    fn ask(&self, question: &Question) -> Said {
        self.0.borrow_mut().push(question.clone());
        Said::Yes
    }
}

struct Session {
    app: TestApp,
    engine: Engine<Trusting>,
    person: Yes,
}

impl Session {
    fn open(name: &str) -> Self {
        let app = TestApp::start(name);
        let mut engine = Engine::new(Trusting::new(&app), false);
        let person = Yes::default();
        let request = Open { session: "s".into(), agent: "Claude Code".into(), app: "Test App".into(), level: Level::Control, reason: "To try".into(), known: vec![] };
        engine.open(request, &person).expect("confirmed");
        Self { app, engine, person }
    }

    fn run(&mut self, op: &str, args: Value) -> Result<Value, String> {
        self.engine.run("s", op, &args, &self.person)
    }

    fn element(&mut self, name: &str) -> Value {
        let snapshot = self.run("snapshot", json!({})).unwrap();
        let elements = snapshot["elements"].as_array().unwrap();
        elements.iter().find(|e| e["name"] == name).unwrap_or_else(|| panic!("no {name} in {snapshot}")).clone()
    }
}

#[test]
#[ignore = "needs the desktop of scripts/check-computer-linux.sh"]
fn an_agent_reads_and_uses_the_app() {
    let mut s = Session::open("uses");
    assert_eq!(s.element("Press me")["role"], "button");
    s.run("click", json!({ "target": "text:Press me" })).unwrap();
    // No input event comes with it: nothing made up a click.
    s.app.says("pressed without an event");
    let title = s.element("Title");
    assert_eq!((&title["role"], &title["value"]), (&json!("text field"), &json!("first")));
    s.run("fill", json!({ "target": title["ref"], "text": "zwölf 열둘" })).unwrap();
    s.app.says("title: zwölf 열둘");
    s.run("click", json!({ "target": title["ref"] })).unwrap();
    s.run("type", json!({ "text": "!" })).unwrap();
    wait_for("the text with one more sign", || s.app.said().lines().any(|line| line.starts_with("title: ") && line.contains('!') && line.contains("열둘")));
    assert_eq!(s.element("Wrap")["checked"], Value::Null);
    s.run("check", json!({ "target": "text:Wrap" })).unwrap();
    s.app.says("wrap: True");
    assert_eq!(s.element("Wrap")["checked"], true);
    assert_eq!(s.element("Off limits")["disabled"], true);
    assert!(s.run("click", json!({ "target": "text:Off limits" })).unwrap_err().contains("disabled"));
    s.run("click", json!({ "target": "text:Second page" })).unwrap();
    s.app.says("page: 1");
    let text = s.run("text", json!({})).unwrap()["text"].as_str().unwrap().to_owned();
    assert!(text.contains("On the second page") && !text.contains("Press me"), "only what is on the screen: {text}");
    assert_eq!(s.person.0.borrow().len(), 1, "only the app was asked about");
    let windows = s.run("windows", json!({})).unwrap();
    assert_eq!(windows["windows"][0]["title"], "cozzle test app");
}

#[test]
#[ignore = "needs the desktop of scripts/check-computer-linux.sh"]
fn a_password_is_never_read_or_filled() {
    let mut s = Session::open("secret");
    // A password field, and a plain field that shows signs in place of what is in it.
    for name in ["Code word", "Pin"] {
        let field = s.element(name);
        assert_eq!((&field["filled"], &field["value"]), (&json!("hidden"), &Value::Null), "{name}");
        for (op, args) in [("fill", json!({ "target": field["ref"], "text": "x" })), ("click", json!({ "target": field["ref"] }))] {
            assert!(s.run(op, args).is_err(), "{op} {name}");
        }
    }
    let all = format!("{}{}", s.run("snapshot", json!({})).unwrap(), s.run("text", json!({})).unwrap());
    assert!(!all.contains("not-for-agents") && !all.contains('●') && !all.contains('•'), "{all}");
    assert!(s.run("screenshot", json!({})).is_err());
}

#[test]
#[ignore = "needs the desktop of scripts/check-computer-linux.sh"]
fn menus_are_read_and_chosen_without_opening_them() {
    let mut s = Session::open("menus");
    let names = |menu: &Value| menu["menu"].as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(names(&s.run("menu", json!({ "path": [] })).unwrap()), ["File", "View"]);
    assert_eq!(names(&s.run("menu", json!({ "path": ["File", "Recent"] })).unwrap()), ["One"], "a menu in the first menu");
    s.run("menu", json!({ "path": ["View", "Zoom In"] })).unwrap();
    s.app.says("menu: Zoom In");
    assert_eq!(s.person.0.borrow().len(), 1);
    s.run("menu", json!({ "path": ["File", "Delete"] })).unwrap();
    s.app.says("menu: Delete");
    let asked = s.person.0.borrow().last().cloned();
    assert!(matches!(asked, Some(Question::Step { what, .. }) if what.contains("File › Delete")));
}

#[test]
#[ignore = "needs the desktop of scripts/check-computer-linux.sh"]
fn a_dialog_asks_about_every_button() {
    let mut s = Session::open("dialog");
    s.run("click", json!({ "target": "text:Open a dialog" })).unwrap();
    wait_for("the dialog", || s.run("exists", json!({ "target": "text:Fine" })).unwrap()["exists"] == true);
    assert_eq!(s.element("Fine")["dialog"], true);
    let before = s.person.0.borrow().len();
    s.run("click", json!({ "target": "text:Fine" })).unwrap();
    assert_eq!(s.person.0.borrow().len(), before + 1);
    s.app.says("dialog closed");
}

#[test]
#[ignore = "needs the desktop of scripts/check-computer-linux.sh"]
fn it_ends_with_the_app_or_a_shell_in_it_or_the_lock() {
    let mut s = Session::open("ends");
    s.app.child.kill().unwrap();
    s.app.child.wait().unwrap();
    assert!(s.run("snapshot", json!({})).unwrap_err().contains("the app closed"));

    let mut s = Session::open("shell");
    s.run("click", json!({ "target": "text:Start a shell" })).unwrap();
    wait_for("the end", || s.run("snapshot", json!({})).is_err_and(|why| why.contains("runs a terminal")));

    // The lock screen of the script reads this file.
    let lock = std::path::PathBuf::from(std::env::var_os("COZZLE_TEST_LOCK").expect("the script says where"));
    let mut s = Session::open("lock");
    std::fs::write(&lock, "locked").unwrap();
    let said = s.run("snapshot", json!({}));
    std::fs::remove_file(&lock).unwrap();
    assert!(said.unwrap_err().contains("locked"));
}

/// The app that Python runs is refused, and so is one that is not there. A small app of the system is found.
#[test]
#[ignore = "needs the desktop of scripts/check-computer-linux.sh"]
fn apps_are_found_by_name_and_told_by_their_file() {
    let app = TestApp::start("found");
    let desktop = desktop();
    wait_for("the test app", || desktop.find("cozzle-test-app").is_ok());
    let found = desktop.find("cozzle-test-app").unwrap();
    assert_eq!((found.pid, found.traits.is_identified), (app.pid(), false));
    assert!(check(&found, Level::See).is_err());
    assert!(desktop.find("No Such App").unwrap_err().contains("not running"));

    let mut child = Command::new("/usr/bin/gnome-calculator").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    wait_for("the calculator", || desktop.find("gnome-calculator").is_ok_and(|app| !desktop.windows(&app).is_empty()));
    let found = desktop.find("Calculator").expect("by its name in the menu");
    assert_eq!((found.id.as_str(), found.name.as_str(), check(&found, Level::Control)), ("gnome-calculator", "Calculator", Ok(())));
    assert!(found.traits.is_vouched && desktop.is_same(&found) && !desktop.runs_terminal(&found));
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(!desktop.is_same(&found));
    let blocked = LinuxDesktop::new(Some("not now")).unwrap();
    assert_eq!(blocked.find("Calculator"), Err("not now".into()));
}
