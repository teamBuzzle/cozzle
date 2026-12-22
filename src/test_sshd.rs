//! Real OpenSSH servers for tests: of the user who runs the tests, on this computer only, with keys and files
//! of their own.

use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::Duration;

const SSHD: &str = "/usr/sbin/sshd";

/// Whether this system has the server. Says so if it has not, because the test then checks nothing.
pub fn is_there() -> bool {
    let is_there = Path::new(SSHD).exists();
    if !is_there {
        eprintln!("skipped: no {SSHD} on this system");
    }
    is_there
}

pub fn user() -> String {
    let me = crate::background::command("id").arg("-un").output().expect("id runs").stdout;
    String::from_utf8(me).expect("a plain name").trim().to_owned()
}

/// Runs ssh-keygen in `dir`.
pub fn keygen(dir: &Path, args: &[&str]) {
    let mut keygen = crate::background::command(crate::ssh_logins::keygen());
    let made = keygen.args(args).current_dir(dir).status();
    assert!(made.is_ok_and(|made| made.success()), "ssh-keygen {args:?}");
}

pub fn make_key(dir: &Path, name: &str) {
    keygen(dir, &["-q", "-t", "ed25519", "-N", "", "-f", name]);
}

pub struct Server {
    child: Child,
    /// Has the keys `host` and `id`, the one that signs in unless `config` says otherwise.
    pub dir: PathBuf,
    pub port: u16,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Server {
    /// `config`: lines for sshd that come before the usual ones, where `@HERE@` stands for the server's folder.
    pub fn start(name: &str, config: &str) -> Self {
        // Not in the system's temporary folder, whose path can be longer than a socket allows, or hold a space.
        let dir = PathBuf::from(format!("/tmp/cozzle-sshd-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        make_key(&dir, "host");
        make_key(&dir, "id");
        // Another program can take the port before sshd does, so try again then.
        for _ in 0..20 {
            let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
            let text = format!(
                "{config}\nPort {port}\nListenAddress 127.0.0.1\nHostKey @HERE@/host\nAuthorizedKeysFile @HERE@/id.pub\n\
                 StrictModes no\nUsePAM no\nPasswordAuthentication no\nKbdInteractiveAuthentication no\nPidFile none\n"
            );
            let file = dir.join("config");
            std::fs::write(&file, text.replace("@HERE@", dir.to_str().unwrap())).unwrap();
            let log = std::fs::File::create(dir.join("log")).unwrap();
            let mut sshd = crate::background::command(SSHD);
            sshd.args(["-D", "-e", "-f"]).arg(&file).stdin(Stdio::null()).stderr(log);
            let mut child = sshd.spawn().unwrap();
            while child.try_wait().unwrap().is_none() {
                if std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
                    return Self { child, dir, port };
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            eprintln!("{}", std::fs::read_to_string(dir.join("log")).unwrap_or_default());
        }
        panic!("sshd does not start");
    }

    /// The line of its key in a known-hosts file.
    pub fn known_host(&self) -> String {
        format!("[127.0.0.1]:{} {}", self.port, std::fs::read_to_string(self.dir.join("host.pub")).unwrap())
    }
}
