#!/bin/sh
# Stands in for the C compiler, archiver, resource compiler and pkg-config of another system when
# scripts/check-push.sh runs Clippy for it. Clippy never links, so a build script only has to find
# its output file, which this creates empty.
case " $* " in
  *" --modversion "*) echo 99.0.0; exit 0 ;;                              # pkg-config
  *" /? "*) echo "OVERVIEW: LLVM Resource Converter"; exit 0 ;;           # asked which resource compiler it is
esac
next=
for arg in "$@"; do
  if [ -n "$next" ]; then : > "$arg"; next=; continue; fi
  case $arg in
    -o | /fo | -fo) next=1 ;;
    -Fo* | /Fo* | /fo*) : > "${arg#???}" ;;
    -out:* | /out:* | -OUT:* | /OUT:*) : > "${arg#?????}" ;;
    *.a) : > "$arg" ;;
  esac
done
