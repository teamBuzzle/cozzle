//! 커밋 작성자 프로필 이미지.
//!
//! 외부로 나가는 것은 작성자 이메일의 MD5 해시뿐이다(Gravatar). GitHub noreply 주소
//! (`<번호>+<로그인>@users.noreply.github.com`)면 주소에 이미 공개된 사용자 번호나 로그인으로 GitHub 프로필 이미지를 받는다.
//! 받은 이미지는 `~/.cache/cozzle/avatars`에 두고, 없다는 응답도 빈 표시 파일로 남겨 다시 묻지 않는다.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use gpui_kit::ImageFormat;

/// 이메일로 이미지 주소를 만든다.
pub fn url(email: &str) -> String {
    let email = email.trim().to_lowercase();
    if let Some(user) = email.strip_suffix("@users.noreply.github.com") {
        return match user.split_once('+') {
            Some((id, _)) if id.bytes().all(|b| b.is_ascii_digit()) => {
                format!("https://avatars.githubusercontent.com/u/{id}?s=64")
            }
            _ if user.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') => {
                format!("https://github.com/{user}.png?size=64")
            }
            _ => gravatar(&email),
        };
    }
    gravatar(&email)
}

fn gravatar(email: &str) -> String {
    format!(
        "https://www.gravatar.com/avatar/{}?s=64&d=404",
        md5_hex(email.as_bytes())
    )
}

fn cache_dir() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    Some(base.join("cozzle/avatars"))
}

/// 캐시에 있으면 그것을, 없으면 curl로 받아 캐시에 넣는다. 이미지가 없으면 None. 블로킹이므로 뒤에서 부른다.
pub fn load(email: &str) -> Option<(ImageFormat, Vec<u8>)> {
    let dir = cache_dir()?;
    let key = md5_hex(email.trim().to_lowercase().as_bytes());
    let (file, none) = (dir.join(&key), dir.join(format!("{key}.none")));
    if none.exists() {
        return None;
    }
    if let Ok(bytes) = fs::read(&file) {
        return format(&bytes).map(|f| (f, bytes));
    }
    fs::create_dir_all(&dir).ok()?;
    let part = dir.join(format!("{key}.part"));
    let ok = Command::new("curl")
        .args(["-sfL", "--max-time", "8", "-o"])
        .arg(&part)
        .arg(url(email))
        .status()
        .is_ok_and(|s| s.success());
    let bytes = ok.then(|| fs::read(&part).ok()).flatten();
    let _ = fs::remove_file(&part);
    match bytes.and_then(|b| format(&b).map(|f| (f, b))) {
        Some((f, bytes)) => {
            let _ = fs::write(&file, &bytes);
            Some((f, bytes))
        }
        None => {
            // ponytail: 없음 표시는 지우기 전까지 남는다. 나중에 사진을 올린 사람은 캐시를 지워야 보인다.
            let _ = fs::write(&none, b"");
            None
        }
    }
}

/// 앞부분 바이트로 PNG·JPEG를 가린다. 그 밖의 형식은 쓰지 않는다.
fn format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(b"\x89PNG") {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(ImageFormat::Jpeg)
    } else {
        None
    }
}

/// RFC 1321 MD5. 이 한 곳에만 쓰여서 의존성을 들이지 않았다.
fn md5_hex(input: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let k: Vec<u32> = (0..64)
        .map(|i| ((i as f64 + 1.).sin().abs() * 4294967296.) as u32)
        .collect();
    let mut msg = input.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((input.len() as u64).wrapping_mul(8)).to_le_bytes());

    let mut h: [u32; 4] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476];
    for chunk in msg.chunks(64) {
        let m: Vec<u32> = chunk
            .chunks(4)
            .map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
            .collect();
        let [mut a, mut b, mut c, mut d] = h;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(k[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d]) {
            *x = x.wrapping_add(y);
        }
    }
    h.iter()
        .flat_map(|x| x.to_le_bytes())
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn md5_matches_rfc_vectors() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            md5_hex(
                b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"
            ),
            "57edf4a22be3c955ac49da2e2107b67a"
        );
    }

    #[test]
    fn picks_avatar_url() {
        assert_eq!(
            url("123+kim@users.noreply.github.com"),
            "https://avatars.githubusercontent.com/u/123?s=64"
        );
        assert_eq!(
            url("kim@users.noreply.github.com"),
            "https://github.com/kim.png?size=64"
        );
        assert_eq!(
            url(" A@B.c "),
            format!(
                "https://www.gravatar.com/avatar/{}?s=64&d=404",
                md5_hex(b"a@b.c")
            )
        );
    }

    #[test]
    fn sniffs_image_format() {
        assert_eq!(format(b"\x89PNG\r\n"), Some(ImageFormat::Png));
        assert_eq!(format(&[0xFF, 0xD8, 0xFF, 0xE0]), Some(ImageFormat::Jpeg));
        assert_eq!(format(b"<html>"), None);
    }
}
