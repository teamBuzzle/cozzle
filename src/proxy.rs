//! Proxy for the app's own `curl` calls (update check, avatars).
//!
//! `curl` already follows `HTTPS_PROXY`/`ALL_PROXY`/`NO_PROXY` from the environment. An app opened
//! from the Dock has none of them, so on macOS the system proxy (Network settings or a configuration
//! profile) is read with `scutil --proxy` and passed to `curl` explicitly. Terminals are not touched:
//! they inherit the environment unchanged.

/// Variables `curl` reads for an HTTPS request; any of them set means the environment decides.
const ENV: &[&str] = &["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"];

/// Extra `curl` arguments: `--proxy` and `--noproxy` from the system proxy, or nothing.
pub fn curl_args() -> &'static [String] {
    static ARGS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    // ponytail: read once per run; a proxy change takes effect after a restart.
    ARGS.get_or_init(|| {
        if ENV.iter().any(|v| std::env::var_os(v).is_some_and(|s| !s.is_empty())) {
            return Vec::new();
        }
        system_proxy().map_or_else(Vec::new, |text| from_scutil(&text))
    })
}

#[cfg(target_os = "macos")]
fn system_proxy() -> Option<String> {
    let out = std::process::Command::new("/usr/sbin/scutil")
        .arg("--proxy")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(not(target_os = "macos"))]
fn system_proxy() -> Option<String> {
    None
}

/// `scutil --proxy` output to `curl` arguments. Uses the HTTPS proxy, else SOCKS.
/// A PAC file (automatic configuration) is not evaluated.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn from_scutil(text: &str) -> Vec<String> {
    let field = |name: &str| {
        text.lines().find_map(|l| {
            let (k, v) = l.split_once(" : ")?;
            (k.trim() == name).then(|| v.trim().to_owned())
        })
    };
    let on = |name: &str| field(name).as_deref() == Some("1");
    let proxy = if on("HTTPSEnable") {
        field("HTTPSProxy").map(|h| format!("http://{h}:{}", field("HTTPSPort").unwrap_or("443".into())))
    } else if on("SOCKSEnable") {
        field("SOCKSProxy").map(|h| format!("socks5h://{h}:{}", field("SOCKSPort").unwrap_or("1080".into())))
    } else {
        None
    };
    let Some(proxy) = proxy.filter(|p| !p.contains(char::is_whitespace)) else {
        return Vec::new();
    };
    let mut args = vec!["--proxy".to_owned(), proxy];
    // Items of `ExceptionsList : <array> { 0 : *.local ... }`. curl matches domain suffixes and CIDR.
    let exceptions: Vec<String> = text
        .lines()
        .skip_while(|l| !l.contains("ExceptionsList"))
        .skip(1)
        .take_while(|l| !l.trim().starts_with('}'))
        .filter_map(|l| l.split_once(" : ").map(|(_, v)| v.trim().trim_start_matches('*').to_owned()))
        .filter(|v| !v.is_empty() && !v.contains([',', ' ']))
        .collect();
    if !exceptions.is_empty() {
        args.extend(["--noproxy".to_owned(), exceptions.join(",")]);
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_curl_proxy_args_from_scutil() {
        let text = "<dictionary> {\n  ExceptionsList : <array> {\n    0 : *.local\n    1 : 169.254/16\n  }\n  FTPPassive : 1\n  HTTPSEnable : 1\n  HTTPSPort : 3128\n  HTTPSProxy : proxy.corp.example\n}\n";
        assert_eq!(
            from_scutil(text),
            ["--proxy", "http://proxy.corp.example:3128", "--noproxy", ".local,169.254/16"]
        );
        let socks = "<dictionary> {\n  SOCKSEnable : 1\n  SOCKSPort : 1080\n  SOCKSProxy : 10.0.0.1\n}\n";
        assert_eq!(from_scutil(socks), ["--proxy", "socks5h://10.0.0.1:1080"]);
        // No proxy turned on: nothing, even with exceptions listed.
        let none = "<dictionary> {\n  ExceptionsList : <array> {\n    0 : *.local\n  }\n  HTTPSEnable : 0\n}\n";
        assert!(from_scutil(none).is_empty());
    }
}
