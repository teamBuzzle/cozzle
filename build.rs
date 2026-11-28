//! macOS에서 .app 번들 없이 실행 파일만 띄워도(개발 실행) 메뉴 막대에 앱 이름이 "Cozzle"로 보이게
//! 실행 파일에 Info.plist를 넣는다. 번들로 띄우면 번들의 Info.plist가 앞선다.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("Info.plist");
    std::fs::write(
        &out,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleName</key>
	<string>Cozzle</string>
	<key>CFBundleDevelopmentRegion</key>
	<string>ko</string>
</dict>
</plist>
"#,
    )
    .unwrap();
    println!(
        "cargo:rustc-link-arg-bin=cozzle=-Wl,-sectcreate,__TEXT,__info_plist,{}",
        out.display()
    );
}
