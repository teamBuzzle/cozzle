//! What the helper asks an X server: whether something lies over its window, the stop key, and how long nobody touched
//! the mouse or the keyboard.

use std::cell::Cell;
use std::time::Duration;

use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::res::{ClientIdMask, ClientIdSpec, ConnectionExt as _};
use x11rb::protocol::screensaver::ConnectionExt as _;
use x11rb::protocol::shape::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, GrabMode, MapState, ModMask, Window, WindowClass};
use x11rb::errors::ReplyError;
use x11rb::rust_connection::RustConnection;

use super::engine::Rect;
use super::rules::is_over;

/// The connection of a program.
type Client = i32;
/// Windows the server made itself, such as the layer of a compositor.
const SERVER: Client = 0;

pub struct X11 {
    conn: RustConnection,
    root: Window,
    /// The window that stood for the window manager at the first look (`over`).
    manager: Cell<Option<Window>>,
}

impl X11 {
    /// The display `DISPLAY` names.
    pub fn connect() -> Option<Self> {
        let (conn, screen) = x11rb::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        Some(Self { conn, root, manager: Cell::new(None) })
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
            (said.bytes_after == 0 && said.format == 8).then(|| modules_in(&said.value).is_none_or(|modules| modules.contains('/')))
        };
        read().unwrap_or(true)
    }

    fn client_of(&self, window: Window) -> Client {
        client_of(window, self.conn.setup().resource_id_mask)
    }

    /// The windows directly inside, from the bottom up. None: no answer.
    fn children(&self, window: Window) -> Option<Vec<Window>> {
        if_there(self.conn.query_tree(window).ok()?.reply()).map(|tree| tree.map(|tree| tree.children).unwrap_or_default())
    }

    fn parent(&self, window: Window) -> Option<Window> {
        // The root has none.
        Some(self.conn.query_tree(window).ok()?.reply().ok()?.parent).filter(|parent| *parent != x11rb::NONE)
    }

    /// The window that stands for the window manager, by the selection that only one program can hold. Zero: there is
    /// none. The property that names it on the root is no proof, because anybody can write there.
    fn manager_window(&self) -> Option<Window> {
        let screen = self.conn.setup().roots.iter().position(|screen| screen.root == self.root)?;
        let name = self.conn.intern_atom(false, format!("WM_S{screen}").as_bytes()).ok()?.reply().ok()?.atom;
        Some(self.conn.get_selection_owner(name).ok()?.reply().ok()?.owner)
    }

    /// The process behind a connection, as the server knows it.
    fn pid_of(&self, client: Client) -> Option<u32> {
        let mask = self.conn.setup().resource_id_mask;
        let spec = ClientIdSpec { client: client.cast_unsigned() << mask.count_ones(), mask: ClientIdMask::LOCAL_CLIENT_PID };
        self.conn.res_query_client_ids(&[spec]).ok()?.reply().ok()?.ids.first()?.value.first().copied()
    }

    /// None: no answer. One that is gone is not shown.
    fn is_shown(&self, window: Window) -> Option<bool> {
        let state = if_there(self.conn.get_window_attributes(window).ok()?.reply())?;
        Some(state.is_some_and(|state| state.map_state == MapState::VIEWABLE && state.class != WindowClass::INPUT_ONLY))
    }

    /// Where a window is in the one around it. Some(None): it is gone.
    fn frame(&self, window: Window) -> Option<Option<Rect>> {
        let said = if_there(self.conn.get_geometry(window).ok()?.reply())?;
        Some(said.map(|g| with_border((g.x, g.y), (g.width, g.height), g.border_width)))
    }

    /// The first program that shows something in `window` and is none of `fine`: the window itself, or one inside of a
    /// window that is. None: no answer.
    fn stranger_in(&self, window: Window, fine: &dyn Fn(Client) -> bool, depth: usize) -> Option<Option<Client>> {
        const DEEPEST: usize = 12;
        let client = self.client_of(window);
        if !fine(client) {
            return Some(Some(client));
        }
        if depth > DEEPEST {
            return None;
        }
        for child in self.children(window)? {
            if self.is_shown(child)?
                && let Some(stranger) = self.stranger_in(child, fine, depth + 1)?
            {
                return Some(Some(stranger));
            }
        }
        Some(None)
    }

    /// Whether the window of another program lies over `window`, also in part and also one that lets clicks through, or
    /// a program made it clear or cut something out of it. True too when nothing can tell.
    pub fn is_covered(&self, window: Window) -> bool {
        self.over(window) != Some(None) || self.is_as_drawn(window) != Some(true)
    }

    /// Whether `window` and the frames around it show all of it. Any program can change that for any window.
    fn is_as_drawn(&self, window: Window) -> Option<bool> {
        let opacity = self.conn.intern_atom(false, b"_NET_WM_WINDOW_OPACITY").ok()?.reply().ok()?.atom;
        let size = self.conn.get_geometry(window).ok()?.reply().ok()?;
        let mut at = window;
        while at != self.root {
            let clear = self.conn.get_property(false, at, opacity, AtomEnum::ANY, 0, 1).ok()?.reply().ok()?;
            let is_solid = clear.type_ == x11rb::NONE || clear.value32().and_then(|mut n| n.next()) == Some(u32::MAX);
            if !is_solid {
                return Some(false);
            }
            for kind in [shape::SK::BOUNDING, shape::SK::CLIP] {
                let parts = self.conn.shape_get_rectangles(at, kind).ok()?.reply().ok()?.rectangles;
                let corner = self.conn.translate_coordinates(window, at, 0, 0).ok()?.reply().ok()?;
                let all = Rect { x: corner.dst_x.into(), y: corner.dst_y.into(), w: size.width.into(), h: size.height.into() };
                let parts = parts.iter().map(|p| Rect { x: p.x.into(), y: p.y.into(), w: p.width.into(), h: p.height.into() });
                if !shows_all(&all, parts) {
                    return Some(false);
                }
            }
            at = self.conn.query_tree(at).ok()?.reply().ok()?.parent;
        }
        Some(true)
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
        let pid = self.pid_of(self.over(window)??)?;
        let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
        Some(super::rules::plain_line(&name, 40)).filter(|name| !name.is_empty())
    }

    /// Some(None): nothing lies over it. None: the server gave no answer, or the window is not on the screen.
    fn over(&self, window: Window) -> Option<Option<Client>> {
        if !self.is_shown(window)? {
            return None;
        }
        let own = self.client_of(window);
        // Nobody else has a place in the card, not even the window manager.
        if let Some(stranger) = self.stranger_in(window, &|client| client == own, 0)? {
            return Some(Some(stranger));
        }
        // Another window manager than at the first look: nothing says any more whose frames are around the card.
        let keeper = self.manager_window()?;
        if self.manager.get().is_some_and(|first| first != keeper) {
            return None;
        }
        self.manager.set(Some(keeper));
        let manager = (keeper != x11rb::NONE).then(|| self.client_of(keeper));
        let manager_pid = manager.and_then(|manager| self.pid_of(manager));
        // A window manager can have more than one connection, as for what it draws.
        let is_manager = |client: Client| Some(client) == manager || (manager_pid.is_some() && self.pid_of(client) == manager_pid);
        let is_fine = |client: Client| client == own || client == SERVER || is_manager(client);
        let mut at = window;
        while at != self.root {
            let (parent, frame) = (self.parent(at)?, self.frame(at)??);
            if parent != self.root && !is_fine(self.client_of(parent)) {
                return Some(Some(self.client_of(parent)));
            }
            let around = self.children(parent)?;
            let place = around.iter().position(|child| *child == at)?;
            for above in &around[place + 1..] {
                let touches = self.is_shown(*above)? && self.frame(*above)?.is_some_and(|other| other.touches(&frame));
                if touches && let Some(stranger) = self.stranger_in(*above, &is_fine, 0)? {
                    return Some(Some(stranger));
                }
            }
            at = parent;
        }
        Some(None)
    }

    /// A window of this connection inside `parent`, which can be another program's.
    #[cfg(test)]
    pub fn put_inside(&self, parent: Window) -> Window {
        use x11rb::protocol::xproto::CreateWindowAux;
        let id = self.conn.generate_id().unwrap();
        // The window manager is not asked about it.
        let how = CreateWindowAux::new().override_redirect(1).background_pixel(0);
        self.conn.create_window(0, id, parent, 0, 0, 200, 200, 0, WindowClass::COPY_FROM_PARENT, 0, &how).unwrap().check().unwrap();
        self.conn.map_window(id).unwrap().check().unwrap();
        id
    }

    #[cfg(test)]
    pub fn take_away(&self, window: Window) {
        self.conn.destroy_window(window).unwrap().check().unwrap();
    }

    /// What a failed test needs to know: the windows from the top down with their programs, the keyboard and the pointer.
    #[cfg(test)]
    pub fn tell(&self) -> String {
        const DEEPEST: usize = 4;
        fn walk(x11: &X11, window: Window, depth: usize, out: &mut String) {
            let pid = x11.pid_of(x11.client_of(window));
            let name = pid.and_then(|pid| std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()).unwrap_or_default();
            let (shown, frame) = (x11.is_shown(window), x11.frame(window));
            out.push_str(&format!("{}{window:#x} {:?} shown {shown:?} {frame:?}\n", "  ".repeat(depth), name.trim_end()));
            if depth < DEEPEST {
                x11.children(window).unwrap_or_default().into_iter().rev().for_each(|child| walk(x11, child, depth + 1, out));
            }
        }
        let focus = self.conn.get_input_focus().ok().and_then(|asked| asked.reply().ok()).map(|said| said.focus);
        let pointer = self.conn.query_pointer(self.root).ok().and_then(|asked| asked.reply().ok()).map(|p| (p.root_x, p.root_y));
        let mut out = format!("keyboard {focus:#x?}, pointer {pointer:?}, window manager {:#x?}\n", self.manager_window());
        walk(self, self.root, 0, &mut out);
        out
    }

    /// Puts a window into another one.
    #[cfg(test)]
    pub fn move_into(&self, window: Window, parent: Window) {
        self.conn.reparent_window(window, parent, 0, 0).unwrap().check().unwrap();
    }

    /// As if the first look had seen this one stand for the window manager.
    #[cfg(test)]
    pub fn saw_manager(&self, window: Window) {
        self.manager.set(Some(window));
    }

    #[cfg(test)]
    pub fn root(&self) -> Window {
        self.root
    }

    #[cfg(test)]
    pub fn show(&self, window: Window, is_shown: bool) {
        let done = if is_shown { self.conn.map_window(window) } else { self.conn.unmap_window(window) };
        done.unwrap().check().unwrap();
    }

    /// The frame around a window. None: it has none.
    #[cfg(test)]
    pub fn frame_around(&self, window: Window) -> Option<Window> {
        self.parent(window).filter(|parent| *parent != self.root)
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

/// The place of a window with its border, which goes around it. Each number can be as large as its type holds.
fn with_border((x, y): (i16, i16), (width, height): (u16, u16), border: u16) -> Rect {
    let edge = 2. * f64::from(border);
    Rect { x: x.into(), y: y.into(), w: f64::from(width) + edge, h: f64::from(height) + edge }
}

/// Some(None): the window is gone, which is an answer too. None: there was no answer.
fn if_there<T>(said: Result<T, ReplyError>) -> Option<Option<T>> {
    use x11rb::protocol::ErrorKind;
    match said {
        Ok(said) => Some(Some(said)),
        Err(ReplyError::X11Error(error)) if matches!(error.error_kind, ErrorKind::Window | ErrorKind::Drawable) => Some(None),
        Err(_) => None,
    }
}

/// Whether one of the parts that a window is cut to holds `all`, but for its edge: window managers round the corners.
fn shows_all(all: &Rect, mut parts: impl Iterator<Item = Rect>) -> bool {
    /// The card keeps its edge free for so long.
    const EDGE: f64 = 16.;
    let (left, top, right, bottom) = (all.x + EDGE, all.y + EDGE, all.x + all.w - EDGE, all.y + all.h - EDGE);
    parts.any(|p| p.x <= left && p.y <= top && right <= p.x + p.w && bottom <= p.y + p.h)
}

/// `Gtk/Modules` in the settings that a desktop hands to its apps (the XSETTINGS specification). Empty: not there.
/// None: the settings are not well formed to their last byte, name something twice, or it is no text.
fn modules_in(settings: &[u8]) -> Option<String> {
    const NUMBER: u8 = 0;
    const TEXT: u8 = 1;
    const COLOR: u8 = 2;
    let mut rest = Bytes { left: settings, is_big: false };
    rest.is_big = match rest.take(4)?[0] {
        0 => false,
        1 => true,
        _ => return None,
    };
    let _serial = rest.number()?;
    let count = rest.number()?;
    let (mut names, mut modules) = (std::collections::HashSet::new(), String::new());
    for _ in 0..count {
        let kind = rest.take(2)?[0];
        let length = rest.short()?;
        let name = rest.padded(length.into())?;
        let _serial = rest.number()?;
        let text = match kind {
            NUMBER => rest.take(4).map(|_| None)?,
            TEXT => {
                let length = rest.number()?;
                Some(rest.padded(usize::try_from(length).ok()?)?)
            }
            COLOR => rest.take(8).map(|_| None)?,
            _ => return None,
        };
        if !names.insert(name) {
            return None;
        }
        if name == b"Gtk/Modules" {
            modules = std::str::from_utf8(text?).ok()?.to_owned();
        }
    }
    rest.left.is_empty().then_some(modules)
}

/// Reads from the start on. None: there is less left than asked for.
struct Bytes<'a> {
    left: &'a [u8],
    is_big: bool,
}

impl<'a> Bytes<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, left) = self.left.split_at_checked(count)?;
        self.left = left;
        Some(taken)
    }

    /// Texts fill up to a multiple of four.
    fn padded(&mut self, count: usize) -> Option<&'a [u8]> {
        self.take(count.checked_next_multiple_of(4)?)?.get(..count)
    }

    fn number(&mut self) -> Option<u32> {
        let bytes = self.take(4)?.try_into().ok()?;
        Some(if self.is_big { u32::from_be_bytes(bytes) } else { u32::from_le_bytes(bytes) })
    }

    fn short(&mut self) -> Option<u16> {
        let bytes = self.take(2)?.try_into().ok()?;
        Some(if self.is_big { u16::from_be_bytes(bytes) } else { u16::from_le_bytes(bytes) })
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
    fn a_border_of_any_size_counts() {
        let huge = with_border((i16::MIN, 0), (u16::MAX, 1), u16::MAX);
        assert_eq!(huge, Rect { x: -32_768., y: 0., w: 196_605., h: 131_071. });
        assert_eq!(with_border((5, 6), (10, 20), 1), Rect { x: 5., y: 6., w: 12., h: 22. });
    }

    #[test]
    fn a_window_with_a_hole_does_not_show_all() {
        let rect = |x: f64, y: f64, w: f64, h: f64| Rect { x, y, w, h };
        let card = rect(1., 20., 400., 200.);
        assert!(shows_all(&card, [rect(0., 0., 402., 221.)].into_iter()));
        assert!(shows_all(&card, [rect(6., 0., 390., 6.), rect(0., 6., 402., 210.), rect(6., 216., 390., 5.)].into_iter()), "round corners");
        assert!(!shows_all(&card, [rect(0., 0., 402., 100.), rect(0., 140., 402., 81.)].into_iter()), "a hole");
        assert!(!shows_all(&card, [].into_iter()));
    }

    enum Set<'a> {
        Number(u32),
        Text(&'a str),
        Color,
    }

    fn settings(records: &[(&str, Set)], is_big: bool) -> Vec<u8> {
        let number = |n: usize| if is_big { (n as u32).to_be_bytes() } else { (n as u32).to_le_bytes() };
        let fill = |out: &mut Vec<u8>| out.resize(out.len().next_multiple_of(4), 0);
        let mut out = vec![u8::from(is_big), 0, 0, 0];
        out.extend([number(7), number(records.len())].concat());
        for (name, value) in records {
            let length = name.len() as u16;
            out.extend([match value { Set::Number(_) => 0, Set::Text(_) => 1, Set::Color => 2 }, 0]);
            out.extend(if is_big { length.to_be_bytes() } else { length.to_le_bytes() });
            out.extend(name.as_bytes());
            fill(&mut out);
            out.extend(number(3));
            match value {
                Set::Number(n) => out.extend(number(*n as usize)),
                Set::Text(text) => {
                    out.extend(number(text.len()));
                    out.extend(text.as_bytes());
                    fill(&mut out);
                }
                Set::Color => out.extend([0; 8]),
            }
        }
        out
    }

    #[test]
    fn libraries_in_the_settings_of_the_desktop_are_read() {
        use Set::{Color, Number, Text};
        let value = "canberra-gtk-module:/home/a/x.so";
        for is_big in [false, true] {
            // Another text that looks like the record comes first.
            let all = [("Net/ThemeName", Text("Gtk/Modules\0\0\0\0\0")), ("Xft/DPI", Number(96)), ("Gtk/ColorX", Color), ("Gtk/Modules", Text(value))];
            assert_eq!(modules_in(&settings(&all, is_big)).as_deref(), Some(value));
            assert_eq!(modules_in(&settings(&all[..3], is_big)).as_deref(), Some(""), "a text is no record");
            let whole = settings(&all, is_big);
            for cut in 0..whole.len() {
                assert_eq!(modules_in(&whole[..cut]), None, "cut at {cut}");
            }
            assert_eq!(modules_in(&[whole, vec![0; 4]].concat()), None, "more than it says");
            let twice = [("Gtk/Modules", Text("a")), ("Gtk/Modules", Text(value))];
            assert_eq!(modules_in(&settings(&twice, is_big)), None, "twice");
            assert_eq!(modules_in(&settings(&[("Gtk/Modules", Number(1))], is_big)), None, "not a text");
        }
        let mut odd = settings(&[("Xft/DPI", Number(1))], false);
        odd[12] = 9;
        assert_eq!(modules_in(&odd), None, "a kind that is not there");
        odd[0] = 2;
        assert_eq!(modules_in(&odd), None, "no order of bytes");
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
