//! Which desktop this is, and whether a confirmation can prove anything on it.
//!
//! On Wayland every program goes through the compositor. GNOME and KDE make up a click for a program only after the
//! person allowed that program to. Other compositors do it for any program, so there a click on "Allow" says nothing.

use std::os::fd::AsRawFd as _;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    X11,
    Gnome,
    Kde,
}

/// Why nothing can be used here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfit {
    /// No desktop at all, such as over SSH.
    NoDesktop,
    /// A Wayland desktop other than GNOME and KDE.
    OtherDesktop,
}

impl Unfit {
    /// For agents.
    pub fn text(self) -> &'static str {
        match self {
            Unfit::NoDesktop => "computer use needs a desktop, and cozzle found none; ask the user to do this step",
            Unfit::OtherDesktop => "computer use works on X11, and on Wayland with GNOME or KDE. This desktop cannot tell the user's own clicks from made-up ones, so it stays off; ask the user to do this step",
        }
    }
}

/// The desktop cozzle runs on. It stays the same for the life of the process.
pub fn here() -> Result<Place, Unfit> {
    static HERE: OnceLock<Result<Place, Unfit>> = OnceLock::new();
    *HERE.get_or_init(|| {
        let is_set = |name: &str| std::env::var_os(name).is_some_and(|value| !value.is_empty());
        let is_wayland = is_set("WAYLAND_DISPLAY") || std::env::var("XDG_SESSION_TYPE").is_ok_and(|kind| kind == "wayland");
        if is_wayland {
            return of_compositor(compositor().as_deref());
        }
        if !is_set("DISPLAY") {
            return Err(Unfit::NoDesktop);
        }
        match super::linux_x11::X11::connect() {
            None => Err(Unfit::NoDesktop),
            // An X server inside a Wayland desktop, whose variables somebody took away.
            Some(x11) if x11.is_inside_wayland() => Err(Unfit::OtherDesktop),
            Some(_) => Ok(Place::X11),
        }
    })
}

/// `name`: the process that made the socket of the compositor.
fn of_compositor(name: Option<&str>) -> Result<Place, Unfit> {
    match name {
        Some("gnome-shell") => Ok(Place::Gnome),
        // Linux keeps 15 characters of `kwin_wayland_wrapper`.
        Some("kwin_wayland" | "kwin_wayland_wr") => Ok(Place::Kde),
        _ => Err(Unfit::OtherDesktop),
    }
}

/// Asks the socket and not a variable such as `XDG_CURRENT_DESKTOP`, which only says what somebody wrote into it.
fn compositor() -> Option<String> {
    let name = std::env::var_os("WAYLAND_DISPLAY").filter(|name| !name.is_empty()).unwrap_or_else(|| "wayland-0".into());
    // An absolute name replaces the folder.
    let path = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join(name);
    let pid = peer_pid(&UnixStream::connect(path).ok()?)?;
    let name = std::fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
    Some(name.trim_end().to_owned())
}

/// The process that made the other end of a socket.
pub fn peer_pid(stream: &UnixStream) -> Option<i32> {
    // SAFETY: a plain struct of numbers, for which all zeroes is valid.
    let mut peer: libc::ucred = unsafe { std::mem::zeroed() };
    let mut size = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: an open socket, and room of the size the call is told.
    let got = unsafe { libc::getsockopt(stream.as_raw_fd(), libc::SOL_SOCKET, libc::SO_PEERCRED, (&raw mut peer).cast(), &raw mut size) };
    (got == 0 && peer.pid > 0).then_some(peer.pid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_desktops_that_ask_before_they_make_up_a_click_are_fit() {
        assert_eq!(of_compositor(Some("gnome-shell")), Ok(Place::Gnome));
        assert_eq!(of_compositor(Some("kwin_wayland")), Ok(Place::Kde));
        assert_eq!(of_compositor(Some("kwin_wayland_wr")), Ok(Place::Kde));
        for other in [Some("sway"), Some("Hyprland"), Some("gnome-shell-x"), Some(""), None] {
            assert_eq!(of_compositor(other), Err(Unfit::OtherDesktop), "{other:?}");
        }
    }

    #[test]
    fn a_socket_tells_who_made_it() {
        let (one, _other) = UnixStream::pair().unwrap();
        assert_eq!(peer_pid(&one), i32::try_from(std::process::id()).ok());
    }
}
