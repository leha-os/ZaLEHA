#!/usr/bin/env bash
set -euo pipefail
sha256sum -c ci/sources.sha256
export ANDROID_NDK_HOME="$ANDROID_HOME/ndk/27.2.12479018"
export CARGO_BUILD_JOBS=2
rustup target add aarch64-linux-android
cargo test --locked --manifest-path core/Cargo.toml --lib --test smoke
for f in app timeline call call-video video-ws mic-worklet; do node --check "mobile-bridge/ralo/static/zalo/$f.js"; done
work=$(mktemp -d)
tar -xf mobile-bridge/sources/ffmpeg.tar.xz -C "$work"
tar -xf mobile-bridge/sources/x264.tar.gz -C "$work"
bash mobile-bridge/codecs.sh "$work"
CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 bash build_rust.sh
bash mobile-bridge/build.sh
cd android
bash gradlew --no-daemon --max-workers=2 :app:assembleDebug :app:assembleRelease -PskipRust=true -PreleaseCode="$VERSION_CODE" -PreleaseName="$VERSION_NAME"
