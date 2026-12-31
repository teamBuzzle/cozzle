//! `Desktop` on Linux: AT-SPI over D-Bus for one app. There is no call here that makes a key press, a click or a pointer
//! movement, and none that takes the keyboard from the window the person types in.
//!
//! Linux asks nobody for a permission: any program of the user can do what this file does. So the rules here hold for
//! agents that go through cozzle, and for nobody else (docs/wiki/Computer-Use.md).

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use smol::future::{block_on, zip};
use zbus::Connection;
use zbus::export::serde::{Serialize, de::DeserializeOwned};
use zbus::zvariant::{DynamicType, OwnedObjectPath, OwnedValue, Type, Value};

use super::engine::{Desktop, Entry, Node, NodeId, Rect, Tree, Window};
use super::linux_identity as identity;
use super::linux_rules::is_masked;
use super::linux_session::Place;
use super::linux_x11::X11;
use super::rules::App;

/// How long an app may take for one answer. Longer, and it counts as gone.
const ANSWER_IN: Duration = Duration::from_secs(2);
/// How long one look at an app may take in all.
const LOOK_FOR: Duration = Duration::from_secs(10);
/// Deeper than any real window; a broken app can report a circle.
const MAX_DEPTH: usize = 80;
/// Longest text read of one element.
const MAX_TEXT: i32 = 20_000;
const GONE: &str = "ref not found: the app removed it; take a new snapshot";

const ACCESSIBLE: &str = "org.a11y.atspi.Accessible";
const ACTION: &str = "org.a11y.atspi.Action";
const COMPONENT: &str = "org.a11y.atspi.Component";
const EDITABLE_TEXT: &str = "org.a11y.atspi.EditableText";
const SELECTION: &str = "org.a11y.atspi.Selection";
const TEXT: &str = "org.a11y.atspi.Text";
const VALUE: &str = "org.a11y.atspi.Value";

/// The numbers of `AtspiRole` that are more than a name here.
mod role {
    pub const ALERT: u32 = 2;
    pub const COLOR_CHOOSER: u32 = 9;
    pub const DIALOG: u32 = 16;
    pub const FILE_CHOOSER: u32 = 19;
    pub const FONT_CHOOSER: u32 = 22;
    pub const MENU: u32 = 33;
    pub const MENU_BAR: u32 = 34;
    pub const PASSWORD: u32 = 40;
    pub const POPUP_MENU: u32 = 41;
    pub const SCROLL_BAR: u32 = 48;
    pub const TOGGLE_BUTTON: u32 = 62;
    pub const APPLICATION: u32 = 75;
}

/// The bits of `AtspiStateType` that count here.
mod state {
    pub const ACTIVE: u64 = 1 << 1;
    pub const CHECKED: u64 = 1 << 4;
    pub const EDITABLE: u64 = 1 << 7;
    pub const FOCUSED: u64 = 1 << 12;
    pub const MODAL: u64 = 1 << 16;
    pub const PRESSED: u64 = 1 << 20;
    pub const SELECTABLE: u64 = 1 << 22;
    pub const SENSITIVE: u64 = 1 << 24;
    pub const SHOWING: u64 = 1 << 25;
    pub const VERTICAL: u64 = 1 << 29;
    pub const HAS_POPUP: u64 = 1 << 42;
}

/// An element: the connection of its app, and its place there.
type Ref = (String, OwnedObjectPath);

/// What every look at an element starts with.
struct Kind {
    role: u32,
    states: u64,
    name: String,
}

impl Kind {
    fn is(&self, bit: u64) -> bool {
        self.states & bit != 0
    }

    fn is_dialog(&self) -> bool {
        const DIALOGS: [u32; 5] = [role::ALERT, role::DIALOG, role::FILE_CHOOSER, role::COLOR_CHOOSER, role::FONT_CHOOSER];
        DIALOGS.contains(&self.role) || self.is(state::MODAL)
    }
}

pub struct LinuxDesktop {
    place: Place,
    /// Why no app can be used at all.
    blocked: Option<&'static str>,
    session: Connection,
    /// The bus of its own that accessibility has.
    bus: Connection,
    system: Option<Connection>,
    x11: Option<X11>,
    /// The start, on the clock that also counts while the computer sleeps.
    start: (Instant, Duration),
    /// What a number of the engine stands for.
    known: RefCell<Vec<Ref>>,
    by_ref: RefCell<HashMap<Ref, NodeId>>,
    /// The process behind each connection. The bus never gives the name of a connection to another one.
    pids: RefCell<HashMap<String, i32>>,
    /// The field the agent clicked. The app is not told: that would take the keyboard from the person.
    cursor: Option<NodeId>,
}

/// The time since the computer started, with sleep.
fn since_boot() -> Duration {
    let mut now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: room for the answer.
    unsafe { libc::clock_gettime(libc::CLOCK_BOOTTIME, &raw mut now) };
    Duration::new(now.tv_sec.cast_unsigned(), u32::try_from(now.tv_nsec).unwrap_or_default())
}

fn connect(builder: zbus::Result<zbus::connection::Builder<'_>>) -> zbus::Result<Connection> {
    block_on(builder?.method_timeout(ANSWER_IN).build())
}

/// One call. None: no answer, or not one of this form.
fn ask<B, R>(bus: &Connection, to: &str, path: &str, interface: &str, method: &str, body: &B) -> Option<R>
where
    B: Serialize + DynamicType,
    R: DeserializeOwned + Type,
{
    block_on(bus.call_method(Some(to), path, Some(interface), method, body)).ok()?.body().deserialize().ok()
}

fn property_of<T: TryFrom<OwnedValue>>(bus: &Connection, to: &str, path: &str, interface: &str, name: &str) -> Option<T> {
    let value: OwnedValue = ask(bus, to, path, "org.freedesktop.DBus.Properties", "Get", &(interface, name))?;
    T::try_from(value).ok()
}

fn session_bus() -> zbus::Result<Connection> {
    connect(zbus::connection::Builder::session())
}

/// Lets apps tell what they show, which many do only once something asks for it.
pub fn turn_on_accessibility() -> bool {
    let set = (("org.a11y.Status", "IsEnabled", Value::from(true)),);
    let call = |bus: Connection| {
        block_on(bus.call_method(Some("org.a11y.Bus"), "/org/a11y/bus", Some("org.freedesktop.DBus.Properties"), "Set", &set.0)).is_ok()
    };
    session_bus().is_ok_and(call)
}

impl LinuxDesktop {
    pub fn new(place: Place, blocked: Option<&'static str>) -> Result<Self, String> {
        let session = session_bus().map_err(|_| "no session bus")?;
        let address: String = ask(&session, "org.a11y.Bus", "/org/a11y/bus", "org.a11y.Bus", "GetAddress", &())
            .ok_or("this desktop has no accessibility service (at-spi2-core)")?;
        let bus = connect(zbus::connection::Builder::address(address.as_str())).map_err(|_| "no accessibility bus")?;
        Ok(Self {
            place,
            blocked,
            session,
            bus,
            system: connect(zbus::connection::Builder::system()).ok(),
            x11: if place == Place::X11 { X11::connect() } else { None },
            start: (Instant::now(), since_boot()),
            known: RefCell::default(),
            by_ref: RefCell::default(),
            pids: RefCell::default(),
            cursor: None,
        })
    }

    fn get<B, R>(&self, at: &Ref, interface: &str, method: &str, body: &B) -> Option<R>
    where
        B: Serialize + DynamicType,
        R: DeserializeOwned + Type,
    {
        ask(&self.bus, &at.0, at.1.as_str(), interface, method, body)
    }

    fn property<T: TryFrom<OwnedValue>>(&self, at: &Ref, interface: &str, name: &str) -> Option<T> {
        property_of(&self.bus, &at.0, at.1.as_str(), interface, name)
    }

    fn pid_of(&self, connection: &str) -> Option<i32> {
        // Only the name of a connection stays with one process.
        if !connection.starts_with(':') {
            return None;
        }
        if let Some(pid) = self.pids.borrow().get(connection) {
            return Some(*pid);
        }
        let pid = pid_on(&self.bus, connection)?;
        self.pids.borrow_mut().insert(connection.to_owned(), pid);
        Some(pid)
    }

    fn is_of(&self, at: &Ref, app: &App) -> bool {
        self.pid_of(&at.0) == Some(app.pid)
    }

    fn children(&self, at: &Ref) -> Option<Vec<Ref>> {
        self.get(at, ACCESSIBLE, "GetChildren", &())
    }

    /// The apps on the bus, each as its first element.
    fn apps(&self) -> Vec<Ref> {
        let Ok(root) = OwnedObjectPath::try_from("/org/a11y/atspi/accessible/root") else { return Vec::new() };
        self.children(&("org.a11y.atspi.Registry".to_owned(), root)).unwrap_or_default()
    }

    /// The app's windows on the screen, the one the person uses first.
    fn tops(&self, app: &App) -> Vec<(Ref, Kind)> {
        let roots = self.apps().into_iter().filter(|root| self.is_of(root, app));
        let windows = roots.flat_map(|root| self.children(&root).unwrap_or_default());
        let own = windows.filter(|window| self.is_of(window, app));
        let mut out: Vec<(Ref, Kind)> = own.filter_map(|window| Some((window.clone(), self.kind(&window)?))).collect();
        out.retain(|(_, kind)| kind.is(state::SHOWING));
        out.sort_by_key(|(_, kind)| !kind.is(state::ACTIVE));
        out
    }

    fn id_of(&self, at: &Ref) -> NodeId {
        *self.by_ref.borrow_mut().entry(at.clone()).or_insert_with(|| {
            let mut known = self.known.borrow_mut();
            known.push(at.clone());
            known.len() as NodeId - 1
        })
    }

    /// The element, when it still belongs to the app.
    fn element(&self, app: &App, id: NodeId) -> Result<Ref, String> {
        let at = usize::try_from(id).ok().and_then(|id| self.known.borrow().get(id).cloned()).ok_or(GONE)?;
        if self.is_of(&at, app) { Ok(at) } else { Err(GONE.into()) }
    }

    /// Three questions at once: each takes a turn of the app.
    fn kind(&self, at: &Ref) -> Option<Kind> {
        let call = |interface: &'static str, method: &'static str, body: (&'static str, &'static str)| {
            let (to, path) = (at.0.as_str(), at.1.as_str());
            async move {
                match body {
                    ("", _) => self.bus.call_method(Some(to), path, Some(interface), method, &()).await,
                    _ => self.bus.call_method(Some(to), path, Some(interface), method, &body).await,
                }
            }
        };
        let role = call(ACCESSIBLE, "GetRole", ("", ""));
        let states = call(ACCESSIBLE, "GetState", ("", ""));
        let name = call("org.freedesktop.DBus.Properties", "Get", (ACCESSIBLE, "Name"));
        let (role, (states, name)) = block_on(zip(role, zip(states, name)));
        let states: Vec<u32> = states.ok()?.body().deserialize().ok()?;
        let name: Option<OwnedValue> = name.ok()?.body().deserialize().ok();
        let bits = |at: usize| u64::from(states.get(at).copied().unwrap_or_default());
        Some(Kind {
            role: role.ok()?.body().deserialize().ok()?,
            states: bits(0) | (bits(1) << 32),
            name: name.and_then(|name| String::try_from(name).ok()).unwrap_or_default(),
        })
    }

    /// The number of the action that presses the element, and of the one that Enter stands for.
    fn action(&self, at: &Ref, wants: &[&str]) -> Option<i32> {
        /// An element with more offers something else than a press.
        const MOST: i32 = 30;
        let count: i32 = self.property(at, ACTION, "NActions")?;
        let names: Vec<String> = (0..count.min(MOST)).map(|n| self.get(at, ACTION, "GetName", &(n,)).unwrap_or_default()).collect();
        // In the order of `wants`, not of the app.
        let found = wants.iter().find_map(|want| names.iter().position(|name| name.to_lowercase() == *want))?;
        i32::try_from(found).ok()
    }

    fn text_of(&self, at: &Ref) -> Option<String> {
        let count: i32 = self.property(at, TEXT, "CharacterCount")?;
        self.get(at, TEXT, "GetText", &(0i32, count.clamp(0, MAX_TEXT)))
    }

    fn frame_of(&self, at: &Ref) -> Option<Rect> {
        /// From the corner of the screen. On Wayland no app knows where it is, and tells its place in the window.
        const ON_SCREEN: u32 = 0;
        let (x, y, w, h): (i32, i32, i32, i32) = self.get(at, COMPONENT, "GetExtents", &(ON_SCREEN,))?;
        let is_real = x != i32::MIN && w > 0 && h > 0;
        is_real.then(|| Rect { x: x.into(), y: y.into(), w: w.into(), h: h.into() })
    }

    fn read(&self, at: &Ref, id: NodeId, kind: Kind, in_dialog: bool) -> Node {
        let interfaces: Vec<String> = self.get(at, ACCESSIBLE, "GetInterfaces", &()).unwrap_or_default();
        let has = |name: &str| interfaces.iter().any(|i| i == name);
        let is_field = kind.is(state::EDITABLE) && has(EDITABLE_TEXT);
        // The text of a password field is never asked for. A field that shows signs in place of one counts too.
        let written = if kind.role == role::PASSWORD || !has(TEXT) { None } else { self.text_of(at) };
        let is_secret = kind.role == role::PASSWORD || (is_field && written.as_deref().is_some_and(is_masked));
        let (role, is_control) = if is_secret { ("password field", true) } else { role_of(kind.role) };
        let number = || self.property::<f64>(at, VALUE, "CurrentValue").filter(|_| has(VALUE)).map(|n| n.to_string());
        let value = written.or_else(number).filter(|value| !is_secret && *value != kind.name);
        let mut actions = Vec::new();
        if is_field {
            if has(ACTION) && self.action(at, &ENTERS).is_some() {
                actions.push("AXConfirm".to_owned());
            }
        } else if (has(ACTION) && self.action(at, &PRESSES).is_some()) || kind.is(state::SELECTABLE) {
            actions.push("AXPress".to_owned());
        }
        if kind.role == role::SCROLL_BAR && kind.is(state::VERTICAL) && has(VALUE) {
            actions.extend(["AXScrollUpByPage".to_owned(), "AXScrollDownByPage".to_owned()]);
        }
        if has(COMPONENT) {
            actions.push("AXScrollToVisible".to_owned());
        }
        let checked = match role {
            "checkbox" | "switch" | "radio button" => Some(kind.is(state::CHECKED)),
            _ if kind.role == role::TOGGLE_BUTTON => Some(kind.is(state::PRESSED) || kind.is(state::CHECKED)),
            _ => None,
        };
        let about = |name: &str| self.property::<String>(at, ACCESSIBLE, name).filter(|text| !text.is_empty() && *text != kind.name);
        Node {
            id,
            role: role.into(),
            hints: ["Description", "HelpText"].into_iter().filter_map(about).collect(),
            ids: about("AccessibleId").into_iter().collect(),
            value,
            is_secret,
            is_editable: is_secret || is_field,
            is_control,
            is_disabled: !kind.is(state::SENSITIVE),
            is_focused: self.cursor.map_or_else(|| kind.is(state::FOCUSED), |cursor| cursor == id),
            checked,
            in_dialog,
            frame: self.frame_of(at).filter(|_| has(COMPONENT)),
            actions,
            name: kind.name,
        }
    }

    fn walk(&self, app: &App, at: &Ref, kind: Kind, depth: usize, in_dialog: bool, look: &mut Look) {
        let is_too_much = look.out.nodes.len() >= look.limit || depth > MAX_DEPTH || Instant::now() >= look.until;
        if is_too_much {
            look.out.is_whole = false;
            return;
        }
        let in_dialog = in_dialog || kind.is_dialog();
        // `menus` reads those.
        let is_leaf = kind.role == role::MENU_BAR;
        let node = self.read(at, self.id_of(at), kind, in_dialog);
        let is_leaf = is_leaf || node.is_secret;
        look.out.nodes.push(node);
        if is_leaf {
            return;
        }
        let Some(children) = self.children(at) else {
            look.out.is_whole = false;
            return;
        };
        for child in children {
            // A part that another process draws, such as web content, says nothing about its password fields here.
            let kind = Some(&child).filter(|child| self.is_of(child, app)).and_then(|child| self.kind(child));
            match kind {
                Some(kind) if kind.is(state::SHOWING) => self.walk(app, &child, kind, depth + 1, in_dialog, look),
                Some(_) => {}
                None => look.out.is_whole = false,
            }
        }
    }

    /// Whether an element sits in a dialog, from the element up. When the way up cannot be read to its end, it does.
    fn is_in_dialog(&self, at: &Ref) -> bool {
        let mut at = at.clone();
        for _ in 0..MAX_DEPTH {
            let Some(kind) = self.kind(&at) else { return true };
            if kind.role == role::APPLICATION {
                return false;
            }
            let Some(parent) = self.parent(&at).filter(|_| !kind.is_dialog()) else { return true };
            at = parent;
        }
        true
    }

    fn parent(&self, at: &Ref) -> Option<Ref> {
        let value: OwnedValue = self.property(at, ACCESSIBLE, "Parent")?;
        <(String, OwnedObjectPath)>::try_from(value).ok()
    }

    /// The menu bars of a window. They lie near its top.
    fn bars(&self, app: &App, at: &Ref, depth: usize) -> Vec<Ref> {
        const DEEPEST: usize = 6;
        let children = self.children(at).unwrap_or_default().into_iter().filter(|child| self.is_of(child, app));
        let mut out = Vec::new();
        for child in children {
            match self.kind(&child) {
                Some(kind) if kind.role == role::MENU_BAR => out.push(child),
                Some(kind) if depth < DEEPEST && kind.is(state::SHOWING) => out.extend(self.bars(app, &child, depth + 1)),
                _ => {}
            }
        }
        out
    }

    /// The entries of a menu, read without opening it. Some apps tell them only once somebody opened it.
    fn entries(&self, app: &App, at: &Ref, depth: usize) -> Vec<Entry> {
        const MOST_LEVELS: usize = 5;
        if depth > MOST_LEVELS {
            return Vec::new();
        }
        let mut out = Vec::new();
        for child in self.children(at).unwrap_or_default().into_iter().filter(|child| self.is_of(child, app)) {
            let Some(kind) = self.kind(&child) else { continue };
            let is_menu = matches!(kind.role, role::MENU | role::POPUP_MENU);
            if kind.name.is_empty() {
                // Some toolkits put the menu itself between an entry and its own entries.
                if is_menu {
                    out.extend(self.entries(app, &child, depth + 1));
                }
                continue;
            }
            let items = self.entries(app, &child, depth + 1);
            let has_menu = is_menu || kind.is(state::HAS_POPUP) || !items.is_empty();
            out.push(Entry { id: self.id_of(&child), name: kind.name.clone(), is_disabled: !kind.is(state::SENSITIVE), has_menu, items });
        }
        out
    }

    /// Runs what the app offers. No answer in time is no failure: after an action that opened a dialog there is none.
    fn act<B: Serialize + DynamicType>(&self, at: &Ref, interface: &str, method: &str, body: &B) -> Result<(), String> {
        let said = block_on(self.bus.call_method(Some(at.0.as_str()), at.1.as_str(), Some(interface), method, body));
        match said {
            // A few apps say nothing about how it went.
            Ok(answer) if answer.body().deserialize::<bool>().unwrap_or(true) => Ok(()),
            Err(zbus::Error::InputOutput(error)) if error.kind() == std::io::ErrorKind::TimedOut => Ok(()),
            _ => Err("the app refused it; take a new snapshot".into()),
        }
    }

    /// An entry of a list or a tab: chosen in the element that holds it.
    fn select(&self, at: &Ref) -> Result<(), String> {
        let index: Option<i32> = self.get(at, ACCESSIBLE, "GetIndexInParent", &());
        let (Some(parent), Some(index)) = (self.parent(at).filter(|parent| parent.0 == at.0), index) else { return Err(GONE.into()) };
        self.act(&parent, SELECTION, "SelectChild", &(index,))
    }

    /// Apps scroll in points, and a bar is as long as the page beside it.
    fn scroll(&self, at: &Ref, is_up: bool) -> Result<(), String> {
        const OF_A_PAGE: f64 = 0.9;
        let number = |name: &str| self.property::<f64>(at, VALUE, name);
        let read = || Some((number("CurrentValue")?, number("MinimumValue")?, number("MaximumValue")?, self.frame_of(at)?.h));
        let (now, low, high, page) = read().ok_or(GONE)?;
        let to = if is_up { now - page * OF_A_PAGE } else { now + page * OF_A_PAGE };
        // Not `clamp`, which panics when an app tells them the wrong way round.
        let set = (VALUE, "CurrentValue", Value::from(to.min(high).max(low)));
        self.act(at, "org.freedesktop.DBus.Properties", "Set", &set)
    }

    fn idle(&self) -> Option<Duration> {
        let ask = |to: &str, path: &str, interface: &str, method: &str| -> Option<Duration> {
            // GNOME and KDE differ in the size of the number.
            let long: Option<u64> = ask(&self.session, to, path, interface, method, &());
            long.or_else(|| ask::<_, u32>(&self.session, to, path, interface, method, &()).map(u64::from)).map(Duration::from_millis)
        };
        match self.place {
            Place::X11 => self.x11.as_ref()?.idle(),
            Place::Gnome => ask("org.gnome.Mutter.IdleMonitor", "/org/gnome/Mutter/IdleMonitor/Core", "org.gnome.Mutter.IdleMonitor", "GetIdletime"),
            Place::Kde => ask("org.freedesktop.ScreenSaver", "/org/freedesktop/ScreenSaver", "org.freedesktop.ScreenSaver", "GetSessionIdleTime"),
        }
    }

    /// What the login service says: whether the session is locked or another one is in front.
    fn is_away_by_login(&self) -> Option<bool> {
        let bus = self.system.as_ref()?;
        let flag = |name: &str| -> Option<bool> {
            property_of(bus, "org.freedesktop.login1", "/org/freedesktop/login1/session/auto", "org.freedesktop.login1.Session", name)
        };
        Some(!flag("Active")? || flag("LockedHint")?)
    }

    /// What the lock screens say. None: there is none.
    fn is_away_by_screen(&self) -> Option<bool> {
        const SCREENS: [(&str, &str); 6] = [
            ("org.gnome.ScreenSaver", "/org/gnome/ScreenSaver"),
            ("org.freedesktop.ScreenSaver", "/org/freedesktop/ScreenSaver"),
            ("org.cinnamon.ScreenSaver", "/org/cinnamon/ScreenSaver"),
            ("org.mate.ScreenSaver", "/org/mate/ScreenSaver"),
            ("org.xfce.ScreenSaver", "/org/xfce/ScreenSaver"),
            ("org.freedesktop.ScreenSaver", "/ScreenSaver"),
        ];
        let has = |name: &str| ask::<_, bool>(&self.session, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "NameHasOwner", &(name,)) == Some(true);
        // Never started for the question.
        let answers = SCREENS.iter().filter(|(name, _)| has(name));
        answers.filter_map(|(name, path)| ask(&self.session, name, path, name, "GetActive", &())).reduce(|one, other| one || other)
    }

    /// Whether the app is what the system asks for saved passwords.
    fn keeps_passwords(&self, pid: i32) -> bool {
        pid_on(&self.session, "org.freedesktop.secrets") == Some(pid)
    }
}

/// How apps call a press, in the order to try.
const PRESSES: [&str; 8] = ["click", "press", "activate", "toggle", "select", "jump", "open", "expand or contract"];
/// What a field does on Enter.
const ENTERS: [&str; 1] = ["activate"];

/// One look at an app.
struct Look {
    out: Tree,
    limit: usize,
    until: Instant,
}

/// The process behind a connection, or behind the owner of a name.
fn pid_on(bus: &Connection, name: &str) -> Option<i32> {
    let pid: u32 = ask(bus, "org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus", "GetConnectionUnixProcessID", &(name,))?;
    i32::try_from(pid).ok()
}

/// Plain words for a role, and whether it is something to use.
fn role_of(role: u32) -> (&'static str, bool) {
    match role {
        7 => ("checkbox", true),
        8 | 35 | 45 | 59 => ("menu item", true),
        11 | 76 => ("combo box", true),
        27 | 26 => ("image", false),
        29 | 73 | 83 | 116 => ("text", false),
        32 | 90 | 91 => ("row", true),
        33 => ("menu", true),
        37 => ("tab", true),
        role::PASSWORD => ("password field", true),
        43 | 62 => ("button", true),
        44 => ("radio button", true),
        49 | 48 => ("scroll area", false),
        51 | 15 => ("slider", true),
        52 => ("stepper", true),
        56 => ("cell", true),
        61 | 79 | 77 => ("text field", true),
        82 | 92..=96 => ("text area", true),
        88 => ("link", true),
        129 => ("menu button", true),
        130 => ("switch", true),
        16 | 23 | 69 | 2 => ("window", false),
        _ => ("group", false),
    }
}

impl Desktop for LinuxDesktop {
    fn now(&self) -> Instant {
        self.start.0 + since_boot().saturating_sub(self.start.1)
    }

    fn find(&self, name: &str) -> Result<App, String> {
        if let Some(why) = self.blocked {
            return Err(why.to_owned());
        }
        let wanted = name.trim().to_lowercase();
        let is_it = |pid: i32, called: &str| {
            let names = identity::names_of(pid);
            names.iter().map(String::as_str).chain([called]).any(|name| name.trim().to_lowercase() == wanted)
        };
        let mut pids: Vec<i32> = Vec::new();
        for root in self.apps() {
            // What the app calls itself only helps to find it: `identify` says what it is.
            let called: String = self.property(&root, ACCESSIBLE, "Name").unwrap_or_default();
            if let Some(pid) = self.pid_of(&root.0).filter(|pid| !pids.contains(pid) && is_it(*pid, &called)) {
                pids.push(pid);
            }
        }
        let mut found: Vec<App> = pids.into_iter().filter_map(identity::identify).collect();
        // Parts of an app without a window can carry its name.
        if found.len() > 1 {
            found.retain(|app| !self.tops(app).is_empty());
        }
        match found.as_mut_slice() {
            [app] => {
                app.traits.fills_passwords = self.keeps_passwords(app.pid);
                Ok(app.clone())
            }
            [] => Err(format!("{name} is not running, or it offers no accessibility; ask the user to open it (or to restart it, if it was open before computer use was turned on), or check the name")),
            _ => Err(format!("{name} runs more than once; ask the user to close the others")),
        }
    }

    fn is_same(&self, app: &App) -> bool {
        identity::is_same(app)
    }

    fn runs_terminal(&self, app: &App) -> bool {
        super::rules::runs_terminal(app.pid, &identity::processes(app.pid))
    }

    /// When nothing can tell, nobody is there.
    fn is_away(&self) -> bool {
        match (self.is_away_by_login(), self.is_away_by_screen()) {
            (None, None) => true,
            (login, screen) => login == Some(true) || screen == Some(true),
        }
    }

    fn is_in_use(&self, app: &App) -> bool {
        const JUST_NOW: Duration = Duration::from_secs(2);
        let is_front = self.tops(app).first().is_some_and(|(_, kind)| kind.is(state::ACTIVE));
        // Where nothing tells how long, the app in front counts as in use.
        is_front && self.idle().is_none_or(|idle| idle < JUST_NOW)
    }

    fn windows(&self, app: &App) -> Vec<Window> {
        let read = |(at, kind): (Ref, Kind)| {
            let id = u32::try_from(self.id_of(&at)).ok()?;
            Some(Window { id, title: kind.name, frame: self.frame_of(&at).unwrap_or_default() })
        };
        self.tops(app).into_iter().filter_map(read).collect()
    }

    fn has_window(&self, app: &App, window: u32) -> bool {
        self.element(app, window.into()).is_ok_and(|at| self.kind(&at).is_some())
    }

    fn tree(&mut self, app: &App, limit: usize) -> Tree {
        let mut look = Look { out: Tree { nodes: Vec::new(), is_whole: true }, limit, until: Instant::now() + LOOK_FOR };
        for (window, kind) in self.tops(app) {
            self.walk(app, &window, kind, 0, false, &mut look);
        }
        look.out
    }

    fn node(&self, app: &App, id: NodeId) -> Option<Node> {
        let at = self.element(app, id).ok()?;
        let kind = self.kind(&at)?;
        Some(self.read(&at, id, kind, self.is_in_dialog(&at)))
    }

    fn menus(&mut self, app: &App) -> Vec<Entry> {
        let windows = self.tops(app);
        let bars = windows.iter().flat_map(|(window, _)| self.bars(app, window, 0));
        bars.flat_map(|bar| self.entries(app, &bar, 0)).collect()
    }

    fn perform(&mut self, app: &App, id: NodeId, action: &str) -> Result<(), String> {
        let at = self.element(app, id)?;
        // Asked again: the number of an action can change.
        let run = |wants: &[&str]| self.action(&at, wants).map(|number| self.act(&at, ACTION, "DoAction", &(number,)));
        match action {
            "AXPress" => run(&PRESSES).unwrap_or_else(|| self.select(&at)),
            "AXConfirm" => run(&ENTERS).unwrap_or_else(|| Err(GONE.into())),
            "AXScrollUpByPage" => self.scroll(&at, true),
            "AXScrollDownByPage" => self.scroll(&at, false),
            "AXScrollToVisible" => {
                const ANYWHERE: u32 = 6;
                self.act(&at, COMPONENT, "ScrollTo", &(ANYWHERE,))
            }
            _ => Err(format!("the app does not offer {action}")),
        }
    }

    fn focus(&mut self, app: &App, id: NodeId) -> Result<(), String> {
        self.element(app, id)?;
        self.cursor = Some(id);
        Ok(())
    }

    fn set_text(&mut self, app: &App, id: NodeId, text: &str) -> Result<(), String> {
        self.act(&self.element(app, id)?, EDITABLE_TEXT, "SetTextContents", &(text,))
    }

    /// Writes the whole field anew: apps do not agree whether an insertion counts letters or bytes.
    fn insert_text(&mut self, app: &App, id: NodeId, text: &str) -> Result<(), String> {
        let at = self.element(app, id)?;
        let count: Option<i32> = self.property(&at, TEXT, "CharacterCount");
        let before = self.text_of(&at).filter(|_| count.is_some_and(|count| count <= MAX_TEXT));
        let before = before.ok_or("the field does not say all that is in it, so nothing was added; use `cozzle computer fill`")?;
        let end = before.chars().count();
        let selected: Option<(i32, i32)> = self.get(&at, TEXT, "GetSelection", &(0i32,)).filter(|(from, to)| from != to);
        let caret = self.property(&at, TEXT, "CaretOffset").unwrap_or(-1);
        // Without a cursor, at the end.
        let place = |offset: i32| usize::try_from(offset).unwrap_or(end).min(end);
        let (one, other) = selected.unwrap_or((caret, caret));
        let (from, to) = (place(one).min(place(other)), place(one).max(place(other)));
        let new: String = before.chars().take(from).chain(text.chars()).chain(before.chars().skip(to)).collect();
        self.set_text(app, id, &new)
    }

    fn picture(&mut self, _: &App, _: u32) -> Result<String, String> {
        Err("pictures are not available on Linux yet; use `cozzle computer snapshot`".into())
    }
}

#[cfg(test)]
#[path = "linux_desktop_tests.rs"]
mod tests;
