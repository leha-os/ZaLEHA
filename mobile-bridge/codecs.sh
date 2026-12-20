#!/bin/bash
set -eu
OUT="$(cd "$(dirname "$0")"/.. && pwd)/android/app/src/main/jniLibs/arm64-v8a"
cd "$1"
export PATH="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin:$PATH"
export CC=aarch64-linux-android26-clang AR=llvm-ar RANLIB=llvm-ranlib STRIP=llvm-strip
PREFIX="$PWD/codec"
cd x264-master
./configure --prefix="$PREFIX" --host=aarch64-linux-android --enable-static --enable-pic --disable-cli --disable-asm --disable-opencl
make -j2 install
cd ../ffmpeg-7.1.1
export PKG_CONFIG_LIBDIR="$PREFIX/lib/pkgconfig"
./configure --arch=aarch64 --target-os=android --enable-cross-compile --cc="$CC" --ar="$AR" --ranlib="$RANLIB" --strip="$STRIP" --nm=nm --disable-asm --disable-autodetect --disable-everything --disable-network --disable-debug --disable-doc --enable-gpl --enable-libx264 --pkg-config-flags=--static --extra-ldflags="-pie -Wl,-z,max-page-size=16384" --enable-pic --enable-protocol=pipe,file,fd --enable-decoder=h264,hevc,mjpeg,png,pcm_s16le,aac --enable-encoder=libx264,mjpeg,pcm_s16le --enable-parser=h264,hevc,mjpeg --enable-demuxer=h264,hevc,mjpeg,image2pipe,jpeg_pipe,mov,s16le --enable-muxer=h264,mjpeg,image2pipe,s16le --enable-filter=scale,pad,fps,setsar,format,select,aresample,transpose
make -j2 ffmpeg_g ffprobe_g
mkdir -p "$OUT"
for tool in ffmpeg ffprobe; do cp "${tool}_g" "$OUT/lib$tool.so"; done
