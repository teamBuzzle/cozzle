# ClusterFuzzLite builder for the cargo-fuzz targets in fuzz/. The targets need no system libraries:
# fuzz/Cargo.toml only depends on libfuzzer-sys, lsp-types and serde_json (no gpui), unlike the app.
# Pinned by digest (tag: latest, resolved 2026-12-07). The image ships a nightly Rust toolchain and cargo-fuzz.
FROM gcr.io/oss-fuzz-base/base-builder-rust@sha256:6f8e76ed447d22b110c981db608e20d9cd4d3a805d4276f356d28f8462314164
COPY . $SRC/cozzle
WORKDIR $SRC/cozzle
COPY .clusterfuzzlite/build.sh $SRC/
