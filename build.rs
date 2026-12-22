//! macOS에서 .app 번들 없이 실행 파일만 띄워도(개발 실행) 메뉴 막대에 앱 이름이 "cozzle"로 보이게
//! 실행 파일에 Info.plist를 넣는다. 번들로 띄우면 번들의 Info.plist가 앞선다.
//!
//! 내용은 릴리스 번들과 같은 assets/macos/Info.plist에서 가져온다. 번들 식별자가 있으면 번들로 보고
//! 알림 센터 API를 불러 프로세스가 죽으므로(src/notify.rs) 번들 전용 키는 뺀다.

/// 번들이 아닌 실행 파일에는 넣지 않는 키.
const BUNDLE_ONLY: [&str; 4] = [
    "CFBundleIdentifier",
    "CFBundleExecutable",
    "CFBundleIconFile",
    "CFBundlePackageType",
];

fn main() {
    let template = "assets/macos/Info.plist";
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={template}");
    // Another checkout wrote to the shared build directory last (.cargo/config.toml).
    println!("cargo:rerun-if-env-changed=COZZLE_CHECKOUT");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    // Browser features that need the web view's help, named once so the code says what it needs:
    // `script_world`, a script world page scripts cannot reach (`browser_world*`), and
    // `page_dialogs`, page alert/confirm/prompt handed to cozzle (`js_dialogs*`).
    println!("cargo::rustc-check-cfg=cfg(script_world)");
    println!("cargo::rustc-check-cfg=cfg(page_dialogs)");
    if matches!(os.as_str(), "macos" | "windows" | "linux") {
        println!("cargo::rustc-cfg=script_world");
        println!("cargo::rustc-cfg=page_dialogs");
    }
    // The optional Chromium engine (`cef_runtime`).
    println!("cargo::rustc-check-cfg=cfg(chromium)");
    if os == "windows" {
        embed_windows_resources();
    }
    if os != "macos" {
        return;
    }
    let is_arm = std::env::var("CARGO_CFG_TARGET_ARCH").is_ok_and(|arch| arch == "aarch64");
    if is_arm && std::env::var_os("CARGO_FEATURE_CHROMIUM_ENGINE").is_some() {
        println!("cargo::rustc-cfg=chromium");
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let plist: String = std::fs::read_to_string(template)
        .unwrap()
        .lines()
        .filter(|line| {
            !BUNDLE_ONLY
                .iter()
                .any(|key| line.contains(&format!("<key>{key}</key>")))
        })
        .map(|line| line.replace("__VERSION__", &version) + "\n")
        .collect();
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("Info.plist");
    std::fs::write(&out, plist).unwrap();
    println!(
        "cargo:rustc-link-arg-bin=cozzle=-Wl,-sectcreate,__TEXT,__info_plist,{}",
        out.display()
    );
}

/// The app icon (Explorer, taskbar and gpui's window icon, which loads icon 1) and the version
/// shown in the file's properties, for both programs.
fn embed_windows_resources() {
    let icon = "assets/icon/cozzle.ico";
    println!("cargo:rerun-if-changed={icon}");
    let root = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let icon = std::path::Path::new(&root).join(icon).display().to_string().replace('\\', "/");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let numbers = ["CARGO_PKG_VERSION_MAJOR", "CARGO_PKG_VERSION_MINOR", "CARGO_PKG_VERSION_PATCH"]
        .map(|name| std::env::var(name).unwrap())
        .join(",");
    let rc = format!(
        r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "cozzle"
      VALUE "FileVersion", "{version}"
      VALUE "ProductName", "cozzle"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("cozzle.rc");
    std::fs::write(&out, rc).unwrap();
    embed_resource::compile(&out, embed_resource::NONE).manifest_required().unwrap();
}
