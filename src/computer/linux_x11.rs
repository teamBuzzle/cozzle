//! What the helper asks an X server: whether something lies over its window, the stop key, and how long nobody touched
//! the mouse or the keyboard.

use std::time::Duration;

use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::res::{ClientIdMask, ClientIdSpec, ConnectionExt as _};
use x11rb::protocol::screensaver::ConnectionExt as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, GrabMode, MapState, ModMask, Window, WindowClass};
use x11rb::rust_connection::RustConnection;

use super::engine::Rect;
use super::rules::{OnScreen, covering, is_over};

/// The connection of a program counts as `pid` here: X tells it for sure, a process number only sometimes.
type Client = i32;
/// Windows the server made itself, such as the layer of a compositor.
const SERVER: Client = 0;

pub struct X11 {
    conn: RustConnection,
    root: Window,
}

impl X11 {
    /// The display `DISPLAY` names.
    pub fn connect() -> Option<Self> {
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        Some(Self { conn, root })
    }

    /// Whether this server draws into a Wayland desktop.
    pub fn is_inside_wayland(&self) -> bool {
        let answer = self.conn.query_extension(b"XWAYLAND").ok().and_then(|asked| asked.reply().ok());
        answer.is_none_or(|answer| answer.present)
    }

    /// How long nobody used the mouse or the keyboard.
    pub fn idle(&self) -> Option<Duration> {
        let info = self.conn.screensaver_query_info(self.root).ok()?.reply().ok()?;
        Some(Duration::from_millis(info.ms_since_user_input.into()))
    }

    /// Whether the settings of the desktop tell apps to load a library from a place they name. The desktop's own ones
    /// have a name alone, which GTK looks up where the system keeps them. True too when the settings cannot be read.
    pub fn names_a_library_by_path(&self) -> bool {
        const LONGEST: u32 = 64 * 1024;
        let atom = |name: &str| self.conn.intern_atom(false, name.as_bytes()).ok()?.reply().ok().map(|said| said.atom);
        let screen = self.conn.setup().roots.iter().position(|screen| screen.root == self.root).unwrap_or_default();
        let read = || {
            let keeper = self.conn.get_selection_owner(atom(&format!("_XSETTINGS_S{screen}"))?).ok()?.reply().ok()?.owner;
            if keeper == x11rb::NONE {
                return Some(false);
            }
            let settings = atom("_XSETTINGS_SETTINGS")?;
            let said = self.conn.get_property(false, keeper, settings, AtomEnum::ANY, 0, LONGEST).ok()?.reply().ok()?;
            (said.bytes_after == 0).then(|| modules_in(&said.value).is_none_or(|modules| modules.contains('/')))
        };
        read().unwrap_or(true)
    }

    fn client_of(&self, window: Window) -> Client {
        client_of(window, self.conn.setup().resource_id_mask)
    }

    fn children(&self, window: Window) -> Option<Vec<Window>> {
        Some(self.conn.query_tree(window).ok()?.reply().ok()?.children)
    }

    /// The window manager draws frames around the windows of others, and marks a window as its own.
    fn manager(&self) -> Option<Client> {
        let name = self.conn.intern_atom(true, b"_NET_SUPPORTING_WM_CHECK").ok()?.reply().ok()?.atom;
        let own = self.conn.get_property(false, self.root, name, AtomEnum::WINDOW, 0, 1).ok()?.reply().ok()?;
        own.value32()?.next().map(|window| self.client_of(window))
    }

    fn is_shown(&self, window: Window) -> bool {
        let state = self.conn.get_window_attributes(window).ok().and_then(|asked| asked.reply().ok());
        state.is_some_and(|state| state.map_state == MapState::VIEWABLE && state.class != WindowClass::INPUT_ONLY)
    }

    /// Whose window a top one shows: with a frame of the window manager around it, that of the one inside.
    fn owner(&self, window: Window, manager: Option<Client>, depth: usize) -> Client {
        const DEEPEST_FRAME: usize = 4;
        let own = self.client_of(window);
        if Some(own) != manager || depth == DEEPEST_FRAME {
            return own;
        }
        let inside = self.children(window).unwrap_or_default().into_iter().filter(|child| self.is_shown(*child));
        inside.map(|child| self.owner(child, manager, depth + 1)).find(|client| Some(*client) != manager).unwrap_or(own)
    }

    /// The one below the root that holds `window`, which can have a frame.
    fn top_of(&self, mut window: Window) -> Option<Window> {
        loop {
            let parent = self.conn.query_tree(window).ok()?.reply().ok()?.parent;
            if parent == self.root {
                return Some(window);
            }
            // The root has none: then this is the root.
            window = Some(parent).filter(|parent| *parent != x11rb::NONE)?;
        }
    }

    /// Whether the window of another program lies over `window`, also in part and also one that lets clicks through.
    /// True too when nothing can tell.
    pub fn is_covered(&self, window: Window) -> bool {
        self.over(window) != Some(None)
    }

    /// Whether the pointer is over `part` of `window`, counted from the top left of the window.
    pub fn is_pointer_over(&self, window: Window, part: &Rect) -> bool {
        let places = || {
            let corner = self.conn.translate_coordinates(window, self.root, 0, 0).ok()?.reply().ok()?;
            let pointer = self.conn.query_pointer(self.root).ok()?.reply().ok()?;
            Some((Rect { x: corner.dst_x.into(), y: corner.dst_y.into(), ..Rect::default() }, pointer))
        };
        places().is_some_and(|(corner, pointer)| is_over(&corner, part, pointer.root_x.into(), pointer.root_y.into()))
    }

    /// The name of the program whose window lies over `window`.
    pub fn covering_name(&self, window: Window) -> Option<String> {
        let over = self.over(window)??;
        let mask = self.conn.setup().resource_id_mask;
        let spec = ClientIdSpec { client: over.cast_unsigned() << mask.count_ones(), mask: ClientIdMask::LOCAL_CLIENT_PID };
        let ids = self.conn.res_query_client_ids(&[spec]).ok()?.reply().ok()?.ids;
        let pid = ids.first()?.value.first().copied()?;
        let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
        Some(super::rules::plain_line(&name, 40)).filter(|name| !name.is_empty())
    }

    /// Some(None): nothing lies over it. None: the server gave no answer, or the window is not on the screen.
    fn over(&self, window: Window) -> Option<Option<Client>> {
        let top = self.top_of(window).filter(|top| self.is_shown(*top))?;
        let manager = self.manager();
        let read = |id: Window| -> Option<OnScreen> {
            if !self.is_shown(id) {
                return None;
            }
            let g = self.conn.get_geometry(id).ok()?.reply().ok()?;
            let edge = 2 * g.border_width;
            let frame = Rect { x: g.x.into(), y: g.y.into(), w: (g.width + edge).into(), h: (g.height + edge).into() };
            Some(OnScreen { pid: self.owner(id, manager, 0), number: id, frame, is_clear: false })
        };
        // The server tells them from the bottom up.
        let windows: Vec<OnScreen> = self.children(self.root)?.into_iter().rev().filter_map(read).collect();
        let is_system = |client: Client| client == SERVER || Some(client) == manager;
        Some(covering(&windows, top, self.client_of(window), is_system))
    }

    /// Calls `pressed` for each Ctrl+Alt+Esc in any app, for the life of the process. False: another program has the key.
    pub fn on_stop_key(self, pressed: impl Fn() + Send + 'static) -> bool {
        if self.grab_stop_key().is_none() {
            return false;
        }
        std::thread::spawn(move || {
            while let Ok(event) = self.conn.wait_for_event() {
                if matches!(event, Event::KeyPress(_)) {
                    pressed();
                }
            }
        });
        true
    }

    fn grab_stop_key(&self) -> Option<()> {
        const ESCAPE: u32 = 0xff1b;
        let setup = self.conn.setup();
        let (first, count) = (setup.min_keycode, setup.max_keycode - setup.min_keycode + 1);
        let map = self.conn.get_keyboard_mapping(first, count).ok()?.reply().ok()?;
        let at = map.keysyms.chunks(map.keysyms_per_keycode.max(1).into()).position(|syms| syms.contains(&ESCAPE))?;
        let key = first + u8::try_from(at).ok()?;
        // Caps Lock and Num Lock count as held keys.
        for lock in [ModMask::default(), ModMask::LOCK, ModMask::M2, ModMask::LOCK | ModMask::M2] {
            let held = ModMask::CONTROL | ModMask::M1 | lock;
            self.conn.grab_key(false, self.root, held, key, GrabMode::ASYNC, GrabMode::ASYNC).ok()?.check().ok()?;
        }
        Some(())
    }
}

/// `Gtk/Modules` in the settings that a desktop hands to its apps (the XSETTINGS specification). Empty: not there.
/// None: something else stands there than a text.
fn modules_in(settings: &[u8]) -> Option<String> {
    const NAME: &[u8] = b"Gtk/Modules";
    /// One byte to fill four, and the serial number.
    const TO_LENGTH: usize = 1 + 4;
    let Some(at) = settings.windows(NAME.len()).position(|part| part == NAME) else { return Some(String::new()) };
    // The kind stands four bytes before the name. 1: a text.
    if at < 4 || settings[at - 4] != 1 {
        return None;
    }
    let length = settings.get(at + NAME.len() + TO_LENGTH..)?;
    let bytes: [u8; 4] = length.get(..4)?.try_into().ok()?;
    let is_big = settings.first() == Some(&1);
    let size = if is_big { u32::from_be_bytes(bytes) } else { u32::from_le_bytes(bytes) };
    Some(String::from_utf8_lossy(length.get(4..)?.get(..usize::try_from(size).ok()?)?).into_owned())
}

/// The upper part of a window's number is that of its program's connection.
fn client_of(window: Window, mask: u32) -> Client {
    /// X gives programs 29 bits. The server marks its own above them.
    const OF_PROGRAMS: u32 = 0x1fff_ffff;
    if window > OF_PROGRAMS { SERVER } else { (window >> mask.count_ones()).cast_signed() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn libraries_in_the_settings_of_the_desktop_are_read() {
        let settings = |kind: u8, value: &str, is_big: bool| {
            let number = |n: u32| if is_big { n.to_be_bytes() } else { n.to_le_bytes() };
            let mut out = vec![u8::from(is_big), 0, 0, 0];
            out.extend([number(7), number(1)].concat());
            out.extend([kind, 0, 0, 0]);
            out.extend(b"Gtk/Modules\0");
            out.extend([number(3), number(value.len() as u32)].concat());
            out.extend(value.as_bytes());
            out
        };
        for is_big in [false, true] {
            let value = "canberra-gtk-module:/home/a/x.so";
            assert_eq!(modules_in(&settings(1, value, is_big)).as_deref(), Some(value));
        }
        assert_eq!(modules_in(&settings(0, "", false)), None, "not a text");
        assert_eq!(modules_in(&settings(1, "abc", false)[..34]), None, "cut off");
        assert_eq!(modules_in(b"\0\0\0\0").as_deref(), Some(""));
    }

    #[test]
    fn a_window_tells_its_connection() {
        const MASK: u32 = 0x001f_ffff;
        assert_eq!(client_of(0x0040_0007, MASK), 2);
        assert_eq!(client_of(0x0040_0007, MASK), client_of(0x005f_ffff, MASK));
        assert_ne!(client_of(0x0040_0007, MASK), client_of(0x0060_0007, MASK));
        assert_eq!((client_of(0x25, MASK), client_of(0x4000_0025, MASK)), (SERVER, SERVER));
    }
}
