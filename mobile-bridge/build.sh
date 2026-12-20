#!/usr/bin/env bash
# Build the Rust core for arm64-v8a and copy it into the Android app.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")" && pwd)"
SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}"
NDK="${ANDROID_NDK_HOME:-$(ls -d "$SDK"/ndk/* | sort -V | tail -1)}"
HOST_TAG="$(uname -s | tr 'A-Z' 'a-z')-x86_64"
TC="$NDK/toolchains/llvm/prebuilt/$HOST_TAG/bin"
API=26
export ANDROID_NDK_ROOT="$NDK" ANDROID_NDK_HOME="$NDK"
export PATH="$TC:$PATH"
export CC_aarch64_linux_android="$TC/aarch64-linux-android$API-clang"
export CXX_aarch64_linux_android="$TC/aarch64-linux-android$API-clang++"
export AR_aarch64_linux_android="$TC/llvm-ar"
export RANLIB_aarch64_linux_android="$TC/llvm-ranlib"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$CC_aarch64_linux_android"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"
cd "$ROOT"
export CMAKE_TOOLCHAIN_FILE_aarch64_linux_android="$ROOT/android.cmake"
export CMAKE_TOOLCHAIN_FILE="$ROOT/android.cmake"
export CFLAGS_aarch64_linux_android="-O2 -fPIC"
cargo build --locked --release --lib --target aarch64-linux-android
OUT="$ROOT/../android/app/src/main/jniLibs/arm64-v8a"
mkdir -p "$OUT"
cp target/aarch64-linux-android/release/libzaleha_mobile.so "$OUT/"
