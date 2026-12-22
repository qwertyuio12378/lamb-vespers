#!/usr/bin/env bash
# ============================================================================
# 血羔晚祷 · LAMB VESPERS —— Rust 原生引擎内核构建脚本
# 用 Android NDK 的 clang 作为 linker，交叉编译 arm64-v8a / armeabi-v7a 的 liblvengine.so，
# 并复制到 android/app/src/main/jniLibs/<abi>/（随后 android/tools/build_apk.sh 会打进 APK）。
#
#   bash rust/build_android.sh
#   需要：rustup（stable + target aarch64-linux-android / armv7-linux-androideabi）、Android NDK
# ============================================================================
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"           # rust/
ROOT="$(cd "$HERE/.." && pwd)"                  # repo root
export PATH="$HOME/.cargo/bin:$PATH"

SDK="${ANDROID_HOME:-/home/user/android-sdk}"
NDK="${ANDROID_NDK_HOME:-}"
if [ -z "$NDK" ]; then
  for d in $(ls "$SDK/ndk" 2>/dev/null | sort -V); do NDK="$SDK/ndk/$d"; done
fi
[ -d "$NDK" ] || { echo "找不到 Android NDK（请设置 ANDROID_NDK_HOME 或 ANDROID_HOME）" >&2; exit 1; }
BIN="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin"
API=24

export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$BIN/aarch64-linux-android${API}-clang"
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="$BIN/armv7a-linux-androideabi${API}-clang"
export CC_aarch64_linux_android="$BIN/aarch64-linux-android${API}-clang"
export CC_armv7_linux_androideabi="$BIN/armv7a-linux-androideabi${API}-clang"
export AR_aarch64_linux_android="$BIN/llvm-ar"
export AR_armv7_linux_androideabi="$BIN/llvm-ar"
export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384"

echo "NDK = $NDK"
cd "$HERE/lvengine"
rustup target list --installed | grep -q aarch64-linux-android || rustup target add aarch64-linux-android
rustup target list --installed | grep -q armv7-linux-androideabi || rustup target add armv7-linux-androideabi

cargo build --release --target aarch64-linux-android
cargo build --release --target armv7-linux-androideabi

DEST="$ROOT/android/app/src/main/jniLibs"
mkdir -p "$DEST/arm64-v8a" "$DEST/armeabi-v7a"
cp -f target/aarch64-linux-android/release/liblvengine.so "$DEST/arm64-v8a/liblvengine.so"
cp -f target/armv7-linux-androideabi/release/liblvengine.so "$DEST/armeabi-v7a/liblvengine.so"

echo "jniLibs:"
ls -la "$DEST"/arm64-v8a/liblvengine.so "$DEST"/armeabi-v7a/liblvengine.so