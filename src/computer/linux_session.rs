//! Whether a confirmation can prove anything on this desktop.
//!
//! X11 tells for each press which device it came from, and keeps one device for programs. On Wayland an app hears
//! nothing about that, so a press on "Allow" would say nothing. Computer use stays off there.

use std::os::fd::AsRawFd as _;
use std::os::unix::net::UnixStream;
use std::sync::OnceLock;

/// Why nothing can be used here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unfit {
    /// No desktop at all, such as over SSH.
    NoDesktop,
    Wayland,
}

impl Unfit {
    /// For agents.
    pub fn text(self) -> &'static str {
        match self {
            Unfit::NoDesktop => "computer use needs a desktop, and cozzle found none; ask the user to do this step",
            Unfit::Wayland => "computer use on Linux works in an X11 session only. On Wayland cozzle cannot tell the user's own clicks from made-up ones, so it stays off; ask the user to do this step",
        }
    }
}

/// Whether the desktop cozzle runs on is fit. It stays the same for the life of the process.
pub fn fit() -> Result<(), Unfit> {
    static FIT: OnceLock<Result<(), Unfit>> = OnceLock::new();
    *FIT.get_or_init(|| {
        let value = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty());
        judge(
            value("WAYLAND_DISPLAY").is_some() || value("XDG_SESSION_TYPE").is_some_and(|kind| kind == "wayland"),
            // An X server can also run inside a Wayland desktop, whose variables somebody took away.
            || value("DISPLAY").and_then(|_| super::linux_x11::X11::connect()).map(|x11| x11.is_inside_wayland()),
        )
    })
}

/// `x11`: whether the X server draws into a Wayland desktop. None: there is no X server.
fn judge(is_wayland: bool, x11: impl FnOnce() -> Option<bool>) -> Result<(), Unfit> {
    if is_wayland {
        return Err(Unfit::Wayland);
    }
    match x11() {
        None => Err(Unfit::NoDesktop),
        Some(true) => Err(Unfit::Wayland),
        Some(false) => Ok(()),
    }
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
    fn only_an_x_server_of_its_own_is_fit() {
        assert_eq!(judge(false, || Some(false)), Ok(()));
        assert_eq!(judge(false, || Some(true)), Err(Unfit::Wayland), "inside a Wayland desktop");
        assert_eq!(judge(true, || Some(false)), Err(Unfit::Wayland));
        assert_eq!(judge(false, || None), Err(Unfit::NoDesktop));
    }

    #[test]
    fn a_socket_tells_who_made_it() {
        let (one, _other) = UnixStream::pair().unwrap();
        assert_eq!(peer_pid(&one), i32::try_from(std::process::id()).ok());
    }
}
