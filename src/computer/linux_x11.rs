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
use super::rules::{OnScreen, covering};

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
    fn a_window_tells_its_connection() {
        const MASK: u32 = 0x001f_ffff;
        assert_eq!(client_of(0x0040_0007, MASK), 2);
        assert_eq!(client_of(0x0040_0007, MASK), client_of(0x005f_ffff, MASK));
        assert_ne!(client_of(0x0040_0007, MASK), client_of(0x0060_0007, MASK));
        assert_eq!((client_of(0x25, MASK), client_of(0x4000_0025, MASK)), (SERVER, SERVER));
    }
}
