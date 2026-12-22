#!/usr/bin/env bash
# 构建 LVEngine 内核的 wasm32 版本（同一份 Rust 源码，供浏览器端 LVEngine 直接同步实例化当内核使用）
# 产物：rust/lvengine.wasm（build.py 会 base64 内嵌进 index.html 的 <script id="lvWasm">）
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"
cd "$HERE/lvengine"
if ! rustup target list --installed 2>/dev/null | grep -q wasm32-unknown-unknown; then
  rustup target add wasm32-unknown-unknown
fi
cargo build --release --target wasm32-unknown-unknown
cp -f target/wasm32-unknown-unknown/release/lvengine.wasm "$HERE/lvengine.wasm"
ls -l "$HERE/lvengine.wasm"
sha256sum "$HERE/lvengine.wasm"