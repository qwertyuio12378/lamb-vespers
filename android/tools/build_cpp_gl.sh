#!/usr/bin/env bash
# ============================================================================
# 血羔晚祷 · LAMB VESPERS —— C++17 多线程 GLES2 渲染器构建脚本（v1.8.0）
# 用 Android NDK clang++ 交叉编译 arm64-v8a / armeabi-v7a 的 liblvglcpp.so，
# 输出到 android/app/src/main/jniLibs/<abi>/（随后 build_apk.sh 打进 APK）。
#
#   ANDROID_HOME=/path/to/android-sdk bash android/tools/build_cpp_gl.sh
# ============================================================================
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
SDK="${ANDROID_HOME:-/home/user/android-sdk}"
NDK="${ANDROID_NDK_HOME:-}"
if [ -z "$NDK" ]; then
  for d in $(ls "$SDK/ndk" 2>/dev/null | sort -V); do NDK="$SDK/ndk/$d"; done
fi
[ -d "$NDK" ] || { echo "找不到 Android NDK（请设置 ANDROID_NDK_HOME 或 ANDROID_HOME）" >&2; exit 1; }
BIN="$NDK/toolchains/llvm/prebuilt/linux-x86_64/bin"
API=24
SRC="$ROOT/android/app/src/main/cpp/lvgl_cpp.cpp"
DEST="$ROOT/android/app/src/main/jniLibs"

echo "NDK = $NDK"
for pair in "arm64-v8a:aarch64-linux-android${API}" "armeabi-v7a:armv7a-linux-androideabi${API}"; do
  ABI="${pair%%:*}"
  TGT="${pair##*:}"
  OUT="$DEST/$ABI/liblvglcpp.so"
  mkdir -p "$DEST/$ABI"
  "$BIN/${TGT}-clang++" -std=c++17 -O2 -fPIC -shared -fvisibility=hidden \
    -ffunction-sections -fdata-sections -Wl,--gc-sections \
    -static-libstdc++ -Wl,-z,max-page-size=16384 -Wl,--no-undefined \
    -landroid -llog -lEGL -lGLESv2 -lm \
    -o "$OUT" "$SRC"
  echo "built $ABI -> $OUT ($(stat -c%s "$OUT") bytes)"
done
"$BIN/llvm-nm" -D --defined-only "$DEST/arm64-v8a/liblvglcpp.so" | grep -c "Java_com_lambvespers_game_LVNativeBridge_nativeCpp" | xargs echo "JNI symbols:"