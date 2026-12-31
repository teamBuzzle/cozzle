//! The closed apps on Linux, by the file name of the program, its package and its entry in the menu. Pure rules, tested
//! on every system.

/// Apps that hold secrets, change protections, or can run commands and drive other apps. A `*` at the end takes every
/// name that starts so. Lowercase.
const REFUSED: &[&str] = &[
    "cozzle*",
    // Password managers and key stores.
    "keepass*", "1password*", "bitwarden*", "lastpass*", "dashlane*", "enpass*", "nordpass*", "proton-pass*", "protonpass*",
    "keeperpasswordmanager*", "roboform*", "authy*", "yubi*", "seahorse*", "kwallet*", "kleopatra*", "kgpg*", "gpa",
    "gnome-secrets*", "gnome-passwords*", "gnome-authenticator*", "pinentry*", "gcr*", "ksecret*",
    // System settings, sign-in and permission windows, system screens.
    "gnome-control-center*", "gnome-tweaks*", "gnome-shell*", "gnome-initial-setup*", "gnome-disk*", "dconf-editor*",
    "systemsettings*", "kcmshell*", "plasmashell*", "plasma-login*", "krunner*", "kwin*", "ksmserver*", "kscreenlocker*",
    "xfce4-settings*", "xfce4-panel*", "xfce4-appfinder*", "xfdesktop*", "mate-control-center*", "mate-panel*",
    "cinnamon*", "lxqt-config*", "lxqt-panel*", "lxqt-policykit*", "mate-polkit*", "xfce-polkit*", "polkit*",
    "unity-control-center*", "xdg-desktop-portal*", "gparted*", "partitionmanager*", "synaptic*", "software-properties*",
    "yast*", "firewall-config*", "blivet-gui*", "timeshift*",
    // Terminals, code editors and anything else with a shell inside.
    "gnome-terminal*", "gnome-console*", "ptyxis*", "kgx", "konsole*", "yakuake*", "xterm*", "uxterm*", "lxterm*", "urxvt*",
    "rxvt*", "st", "alacritty*", "kitty*", "foot", "footclient*", "wezterm*", "tilix*", "terminator*", "guake*", "tilda*",
    "terminology*", "xfce4-terminal*", "mate-terminal*", "qterminal*", "ghostty*", "warp*", "tabby*", "hyper", "rio",
    "contour*", "cool-retro-term*", "deepin-terminal*", "blackbox*", "putty*", "termius*",
    "code", "code-*", "codium*", "vscodium*", "cursor*", "windsurf*", "zed", "zed-*", "zeditor*", "sublime_text*",
    "sublime-text*", "kate", "kdevelop*", "gnome-builder*", "emacs*", "gvim*", "vim*", "nvim*", "neovide*", "geany*",
    "eclipse*", "netbeans*", "idea*", "pycharm*", "webstorm*", "clion*", "goland*", "rider*", "phpstorm*", "rubymine*",
    "rustrover*", "datagrip*", "studio", "studio64*", "android-studio*", "qtcreator*", "lapce*", "pulsar*", "claude*",
    "codex*", "docker*", "podman*",
    // Automation tools and what looks into other apps.
    "autokey*", "xdotool*", "ydotool*", "actiona*", "accerciser*", "d-feet*", "d-spy*", "rofi*", "ulauncher*", "albert*",
    // Browsers.
    "firefox*", "chrome*", "google-chrome*", "chromium*", "brave*", "opera*", "vivaldi*", "microsoft-edge*", "msedge*",
    "epiphany*", "falkon*", "konqueror*", "midori*", "librewolf*", "waterfox*", "zen", "zen-*", "tor-browser*",
    "torbrowser*", "qutebrowser*", "seamonkey*", "palemoon*",
    // Other computers.
    "remmina*", "vinagre*", "gnome-connections*", "krdc*", "rdesktop*", "xfreerdp*", "wlfreerdp*", "teamviewer*",
    "anydesk*", "rustdesk*", "vncviewer*", "tigervnc*", "nxplayer*", "virtualbox*", "vmware*", "vmplayer*", "gnome-boxes*",
    "virt-*", "qemu*", "parsec*", "waydroid*",
];

/// Apps an agent may look at but not use: they start other apps, install, or end programs.
const SEE_ONLY: &[&str] = &[
    "nautilus*", "dolphin", "thunar*", "nemo*", "caja*", "pcmanfm*", "gnome-software*", "plasma-discover*",
    "gnome-system-monitor*", "resources", "ksysguard*", "plasma-systemmonitor*", "xfce4-taskmanager*",
    "mate-system-monitor*",
];

/// Programs that run others written as text, or stand between an app and the system. Linux tells their own name, never
/// that of the app, so nothing says which app it is.
const STAND_INS: &[&str] = &[
    "python*", "pypy*", "perl*", "ruby*", "node*", "deno*", "bun", "gjs*", "cjs*", "java*", "mono*", "dotnet*", "php*",
    "lua*", "guile*", "tclsh*", "wish*", "qml*", "electron*", "wine*", "sh", "bash", "dash", "zsh", "fish", "busybox*",
    "xdg-dbus-proxy*", "bwrap*", "ld-linux*", "ld-musl*", "ld.so*", "webkitwebprocess*",
];

/// Categories of a menu entry (the desktop menu specification) that say what an app can do.
const REFUSED_CATEGORIES: &[&str] =
    &["TerminalEmulator", "WebBrowser", "IDE", "Settings", "DesktopSettings", "PackageManager", "RemoteAccess", "Debugger"];

pub fn is_refused(name: &str) -> bool {
    super::rules::is_listed(name, REFUSED)
}

pub fn is_see_only(name: &str) -> bool {
    super::rules::is_listed(name, SEE_ONLY)
}

pub fn is_stand_in(name: &str) -> bool {
    super::rules::is_listed(name, STAND_INS)
}

/// An entry of the system's menu, as far as it says what an app is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MenuEntry {
    /// The program it starts, as written there.
    pub program: String,
    /// Its plain name, then the names in other languages.
    pub names: Vec<String>,
    pub is_browser: bool,
    pub is_refused: bool,
    pub is_hidden: bool,
}

impl MenuEntry {
    /// Reads a `.desktop` file. None: it starts no program.
    pub fn parse(text: &str) -> Option<Self> {
        let mut entry = Self::default();
        let mut is_main = false;
        for line in text.lines().map(str::trim) {
            if line.starts_with('[') {
                is_main = line == "[Desktop Entry]";
            }
            let Some((key, value)) = line.split_once('=').filter(|_| is_main) else { continue };
            let (key, value) = (key.trim(), value.trim());
            match key {
                "Name" => entry.names.insert(0, value.to_owned()),
                "Exec" => entry.program = program_of(value).to_owned(),
                "NoDisplay" => entry.is_hidden = value == "true",
                "Categories" => entry.is_refused = value.split(';').any(|c| REFUSED_CATEGORIES.contains(&c)),
                "MimeType" => entry.is_browser = value.split(';').any(|m| matches!(m, "x-scheme-handler/http" | "x-scheme-handler/https")),
                _ if key.starts_with("Name[") => entry.names.push(value.to_owned()),
                _ => {}
            }
        }
        (!entry.program.is_empty()).then_some(entry)
    }
}

/// The program in an `Exec` line, behind `env` and its variables.
fn program_of(exec: &str) -> &str {
    let mut words = exec.split_whitespace().map(|word| word.trim_matches('"'));
    words.find(|word| !word.contains('=') && file_name(word) != "env").unwrap_or_default()
}

pub fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or_default()
}

/// What `/proc/<pid>/stat` says.
#[derive(Clone, Debug, PartialEq)]
pub struct Stat {
    pub name: String,
    pub parent: i32,
    pub terminal: u32,
    /// Clock ticks after the start of the computer.
    pub started: u64,
}

impl Stat {
    /// The name stands in brackets and can hold brackets and spaces itself.
    pub fn parse(text: &str) -> Option<Self> {
        let (head, tail) = text.rsplit_once(')')?;
        let (_, name) = head.split_once('(')?;
        let fields: Vec<&str> = tail.split_whitespace().collect();
        // The fields after the name start with the third.
        let field = |number: usize| fields.get(number - 3).copied();
        let terminal: i32 = field(7)?.parse().ok()?;
        Some(Self { name: name.into(), parent: field(4)?.parse().ok()?, terminal: terminal.cast_unsigned(), started: field(22)?.parse().ok()? })
    }
}

/// The group that the desktop made for one app when it started it, from `/proc/<pid>/cgroup`. A program that leaves its
/// parent stays in it.
pub fn app_scope(cgroup: &str) -> Option<&str> {
    let path = cgroup.lines().find_map(|line| line.strip_prefix("0::"))?;
    let own = path.rsplit('/').next()?;
    (own.starts_with("app-") && (own.ends_with(".scope") || own.ends_with(".service"))).then_some(path)
}

/// Whether a text is what a field shows in place of a password: one sign again and again.
pub fn is_masked(text: &str) -> bool {
    const SIGNS: [char; 6] = ['●', '•', '*', '∙', '⚫', '◦'];
    let mut signs = text.chars();
    signs.next().is_some_and(|first| SIGNS.contains(&first) && signs.all(|c| c == first))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lists_are_lowercase() {
        for entry in [REFUSED, SEE_ONLY, STAND_INS].iter().flat_map(|list| list.iter()) {
            assert_eq!(*entry, entry.to_lowercase(), "would never match");
        }
    }

    #[test]
    fn closed_apps_are_told_by_their_program() {
        for name in [
            "keepassxc", "seahorse", "gnome-control-center", "gnome-terminal-server", "konsole", "code", "firefox-bin", "cozzle",
            "remmina", "xterm", "Bitwarden", "systemsettings", "epiphany-browser",
        ] {
            assert!(is_refused(name), "{name}");
        }
        for name in ["gnome-calculator", "gnome-text-editor", "gedit", "kcalc", "thunderbird", "evince", "stellarium", "zenity", "footage"] {
            assert!(!is_refused(name) && !is_see_only(name) && !is_stand_in(name), "{name}");
        }
        assert!(is_see_only("nautilus") && is_see_only("plasma-discover") && !is_see_only("dolphin-emu"));
        for name in ["python3.12", "gjs-console", "electron30", "java", "bash", "xdg-dbus-proxy", "wine64-preloader"] {
            assert!(is_stand_in(name), "{name}");
        }
    }

    #[test]
    fn a_menu_entry_says_what_an_app_can_do() {
        let read = |more: &str| MenuEntry::parse(&format!("[Desktop Entry]\nName[ko]=메모\nName=Notes\nExec=env A=b \"/usr/bin/notes\" %U\n{more}")).unwrap();
        let plain = read("Categories=GNOME;Utility;\nMimeType=text/plain;\n[Desktop Action new]\nName=New Note\nExec=notes --new\nCategories=TerminalEmulator;");
        assert_eq!((plain.program.as_str(), plain.names.as_slice()), ("/usr/bin/notes", &["Notes".to_owned(), "메모".to_owned()][..]));
        assert!(!plain.is_browser && !plain.is_refused && !plain.is_hidden, "only the entry itself counts");
        assert!(read("Categories=System;TerminalEmulator;").is_refused);
        assert!(read("MimeType=text/html;x-scheme-handler/https;").is_browser);
        assert!(read("NoDisplay=true").is_hidden);
        assert_eq!(MenuEntry::parse("[Desktop Entry]\nName=Link\nURL=https://example.test"), None);
    }

    #[test]
    fn a_process_line_is_read_whatever_its_name_is() {
        let line = "42 (a) b (c) S 7 42 42 34817 42 4194304 1 0 0 0 1 1 0 0 20 0 1 0 98765 1 1 1";
        assert_eq!(Stat::parse(line), Some(Stat { name: "a) b (c".into(), parent: 7, terminal: 34817, started: 98765 }));
        assert_eq!(Stat::parse("42 (short) S 7"), None);
    }

    #[test]
    fn only_a_group_of_one_app_counts() {
        let of = |path: &str| app_scope(&format!("0::{path}\n")).map(str::to_owned);
        let app = "/user.slice/user-1000.slice/user@1000.service/app.slice/app-gnome-org.gnome.gedit-4242.scope";
        assert_eq!(of(app).as_deref(), Some(app));
        for path in ["/user.slice/user-1000.slice/session-2.scope", "/", "/user.slice/user-1000.slice/user@1000.service/app.slice/vte-spawn-1.scope"] {
            assert_eq!(of(path), None, "{path}");
        }
        assert_eq!(app_scope("12:cpu:/app-x.scope\n"), None);
    }

    #[test]
    fn signs_in_place_of_a_password_are_seen() {
        assert!(is_masked("●●●●") && is_masked("*") && is_masked("••"));
        assert!(!is_masked("") && !is_masked("* item") && !is_masked("●•") && !is_masked("aaaa"));
    }
}
