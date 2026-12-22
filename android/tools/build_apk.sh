#!/usr/bin/env bash
# ============================================================================
# 血羔晚祷 · LAMB VESPERS —— 免 Gradle 直构脚本（aapt2 + javac + d8 + zipalign + apksigner）
# 只依赖 JDK 11+ 与 Android SDK（build-tools / platforms），无需联网下载任何 Gradle 插件。
#
#   ANDROID_HOME=/path/to/android-sdk bash tools/build_apk.sh
#   VERSION_NAME=1.0.1 VERSION_CODE=2 bash tools/build_apk.sh
# ============================================================================
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
PROJ="$(cd "$HERE/.." && pwd)"                 # android/
MAIN="$PROJ/app/src/main"
SDK="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-/home/user/android-sdk}}"
VERSION_NAME="${VERSION_NAME:-1.0.0}"
VERSION_CODE="${VERSION_CODE:-1}"
MIN_SDK=24
TARGET_SDK=34
KS="$PROJ/keystore/lamb-vespers.jks"
KS_ALIAS="lambvespers"
KS_PASS="lambvespers"

if [ ! -d "$SDK" ]; then echo "找不到 Android SDK：$SDK（请设置 ANDROID_HOME）" >&2; exit 1; fi

# 选 build-tools（取版本号最高且带 aapt2 的一档）
BT=""
for d in $(ls "$SDK/build-tools" 2>/dev/null | sort -V); do
  [ -x "$SDK/build-tools/$d/aapt2" ] && BT="$SDK/build-tools/$d"
done
[ -n "$BT" ] || { echo "build-tools 里没有 aapt2" >&2; exit 1; }

# 选 platform（优先 android-34，其次已安装的最高版本）
PLATFORM_JAR=""
if [ -f "$SDK/platforms/android-34/android.jar" ]; then
  PLATFORM_JAR="$SDK/platforms/android-34/android.jar"
else
  for d in $(ls "$SDK/platforms" 2>/dev/null | sort -V); do
    [ -f "$SDK/platforms/$d/android.jar" ] && PLATFORM_JAR="$SDK/platforms/$d/android.jar"
  done
fi
[ -n "$PLATFORM_JAR" ] || { echo "platforms 里没有 android.jar" >&2; exit 1; }

# 选 javac：PATH 里没有就找 JAVA_HOME / 常见 JDK 安装目录
JAVAC="$(command -v javac || true)"
if [ -z "$JAVAC" ]; then
  for c in "${JAVA_HOME:-}/bin/javac" /home/user/jdk17/bin/javac /home/user/tools/jdk17/bin/javac /home/user/jdk-17.0.12+7/bin/javac /usr/lib/jvm/java-17-openjdk-amd64/bin/javac; do
    if [ -x "$c" ]; then JAVAC="$c"; break; fi
  done
fi
[ -n "$JAVAC" ] || { echo "找不到 javac，请安装 JDK 17 并设置 JAVA_HOME" >&2; exit 1; }

echo "SDK      = $SDK"
echo "javac    = $JAVAC ($("$JAVAC" -version 2>&1))"
echo "build-tools = $BT"
echo "platform = $PLATFORM_JAR"

OUT="$PROJ/build"
rm -rf "$OUT"; mkdir -p "$OUT/gen" "$OUT/classes" "$OUT/dex"

# 0) 签名密钥（仓库内已带一把；缺失时自动生成，保证后续版本可覆盖安装）
if [ ! -f "$KS" ]; then
  mkdir -p "$(dirname "$KS")"
  keytool -genkeypair -keystore "$KS" -alias "$KS_ALIAS" -keyalg RSA -keysize 2048 -validity 10000 \
    -storepass "$KS_PASS" -keypass "$KS_PASS" -dname "CN=LAMB VESPERS, OU=Game, O=LambVespers, C=CN" >/dev/null 2>&1
  echo "generated keystore: $KS"
fi

# 1) 编译资源
"$BT/aapt2" compile --dir "$MAIN/res" -o "$OUT/res.zip"

# 2) 链接资源 + 打资产（assets/index.html 整包内嵌）+ 生成 R.java
"$BT/aapt2" link \
  -o "$OUT/base-unsigned.apk" \
  -I "$PLATFORM_JAR" \
  --manifest "$MAIN/AndroidManifest.xml" \
  -A "$MAIN/assets" \
  --min-sdk-version "$MIN_SDK" \
  --target-sdk-version "$TARGET_SDK" \
  --version-code "$VERSION_CODE" \
  --version-name "$VERSION_NAME" \
  --java "$OUT/gen" \
  "$OUT/res.zip" \
  --auto-add-overlay

# 3) 编译 Java
find "$OUT/gen" "$MAIN/java" -name "*.java" > "$OUT/sources.txt"
"$JAVAC" -encoding UTF-8 -source 8 -target 8 -Xlint:-options \
  -bootclasspath "$PLATFORM_JAR" -d "$OUT/classes" @"$OUT/sources.txt"

# 4) dex
"$BT/d8" --lib "$PLATFORM_JAR" --release --min-api "$MIN_SDK" --output "$OUT/dex" $(find "$OUT/classes" -name "*.class")

# 5) 打进 APK + 对齐 + 签名
( cd "$OUT/dex" && zip -q -X "$OUT/base-unsigned.apk" classes.dex )

# 4b) 原生库（Rust 引擎内核 liblvengine.so → APK 内 lib/<abi>/liblvengine.so，不压缩存储）
if [ -d "$MAIN/jniLibs" ] && [ -n "$(find "$MAIN/jniLibs" -name '*.so' -print -quit 2>/dev/null)" ]; then
  rm -rf "$OUT/libstage"; mkdir -p "$OUT/libstage/lib"
  for abi_dir in "$MAIN"/jniLibs/*/; do
    abi="$(basename "$abi_dir")"
    ls "$abi_dir"*.so >/dev/null 2>&1 || continue
    mkdir -p "$OUT/libstage/lib/$abi"
    cp -f "$abi_dir"*.so "$OUT/libstage/lib/$abi/"
  done
  ( cd "$OUT/libstage" && find lib -type f -name '*.so' | zip -q -X -0 "$OUT/base-unsigned.apk" -@ )
  echo "native libs:"; ( cd "$OUT/libstage" && find lib -type f -name '*.so' | sort )
else
  echo "WARN: jniLibs 下没有 .so（先跑 bash rust/build_android.sh），本次 APK 不含 liblvengine.so（页面仍可用内嵌 lvengine.wasm 的同一份 Rust 内核运行）" >&2
fi
"$BT/zipalign" -f -p 4 "$OUT/base-unsigned.apk" "$OUT/aligned.apk"
APK_NAME="lamb-vespers-v${VERSION_NAME}.apk"
"$BT/apksigner" sign --ks "$KS" --ks-key-alias "$KS_ALIAS" --ks-pass "pass:$KS_PASS" --key-pass "pass:$KS_PASS" \
  --out "$OUT/$APK_NAME" "$OUT/aligned.apk"
"$BT/apksigner" verify --verbose "$OUT/$APK_NAME" | head -5

# 6) 同步一份到仓库 apk/ 目录（若存在）
REPO_APK_DIR="$(cd "$PROJ/.." && pwd)/apk"
if [ -d "$REPO_APK_DIR" ]; then cp -f "$OUT/$APK_NAME" "$REPO_APK_DIR/$APK_NAME"; fi

ls -la "$OUT/$APK_NAME"
echo "BUILT: $OUT/$APK_NAME (versionName=$VERSION_NAME, versionCode=$VERSION_CODE, minSdk=$MIN_SDK, targetSdk=$TARGET_SDK)"