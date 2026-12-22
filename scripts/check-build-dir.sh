#!/bin/sh
# Worktrees share one cargo build directory (.claude/settings.json). Checks, with two tiny checkouts of
# one package, that clippy, the program and the tests of one checkout never come from the other, and
# that they still share their dependencies. Uses this repository's build.rs, .cargo/config.toml and
# settings, so it fails when one of them loses its part. Takes a few seconds and needs no network.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

setting() { sed -n "s/^ *\"$1\": *\"\(.*\)\".*/\1/p" "$root/.claude/settings.json"; }
CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER=$(setting CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER)
[ -n "$CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER" ] || { echo "check-build-dir: no workspace wrapper in .claude/settings.json" >&2; exit 1; }
export CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER CARGO_BUILD_BUILD_DIR="$tmp/shared"
unset CARGO_TARGET_DIR RUSTC_WORKSPACE_WRAPPER COZZLE_CHECKOUT

for name in good bad; do
  dir=$tmp/$name
  mkdir -p "$dir/src" "$dir/.cargo" "$dir/assets/macos" "$tmp/dep/src"
  cp "$root/build.rs" "$dir/"
  cp "$root/.cargo/config.toml" "$dir/.cargo/"
  cp "$root/assets/macos/Info.plist" "$dir/assets/macos/"
  printf '[package]\nname = "cozzle"\nversion = "0.0.0"\nedition = "2024"\n[dependencies]\ndep = { path = "../dep" }\n[build-dependencies]\nembed-resource = { path = "../embed-resource" }\n' > "$dir/Cargo.toml"
done
printf '[package]\nname = "dep"\nversion = "0.0.0"\nedition = "2024"\n' > "$tmp/dep/Cargo.toml"
: > "$tmp/dep/src/lib.rs"
# build.rs names this crate for the Windows icon. A stand-in, so that nothing comes from the network.
mkdir -p "$tmp/embed-resource/src"
printf '[package]\nname = "embed-resource"\nversion = "0.0.0"\nedition = "2024"\n' > "$tmp/embed-resource/Cargo.toml"
cat > "$tmp/embed-resource/src/lib.rs" <<'RUST'
pub const NONE: () = ();
pub struct Done;
impl Done {
    pub fn manifest_required(self) -> Result<(), String> { Ok(()) }
}
pub fn compile(_: &std::path::Path, _: ()) -> Done { Done }
RUST
printf 'fn main() { println!("good"); }\n#[test]\nfn check() {}\n' > "$tmp/good/src/main.rs"
printf 'async fn f() {}\nfn main() { println!("bad"); let _ = f(); }\n#[test]\nfn check() { panic!() }\n' > "$tmp/bad/src/main.rs"
# Older than anything the other checkout builds, as in a worktree nobody edited for a while.
find "$tmp/bad" -type f -exec touch -t 202001010000 {} +

in_dir() { (cd "$tmp/$1" && shift && "$@") > "$tmp/log" 2>&1; }
fail() { echo "check-build-dir: $1" >&2; cat "$tmp/log" >&2; exit 1; }
in_dir good cargo clippy --offline -- -D warnings || fail "clippy failed on the good checkout"
in_dir good cargo test --offline || fail "the good checkout's test failed"
in_dir good cargo build --offline || fail "the good checkout did not build"
if in_dir bad cargo clippy --offline -- -D warnings; then fail "clippy passed on another checkout's result"; fi
grep -q 'non-binding `let` on a future' "$tmp/log" || fail "clippy failed for another reason"
if in_dir bad cargo test --offline; then fail "the test passed with another checkout's program"; fi
grep -q 'test check ... FAILED' "$tmp/log" || fail "the test failed for another reason"
in_dir bad cargo run --offline || fail "the bad checkout did not run"
grep -qx bad "$tmp/log" || fail "cargo ran another checkout's program"
in_dir good cargo test --offline || fail "the good checkout took the other one's program"
if grep -q 'Compiling' "$tmp/log"; then fail "a checkout compiles again after the other one built"; fi
echo "check-build-dir: each checkout got its own results"
