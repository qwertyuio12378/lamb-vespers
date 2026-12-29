

## 31. v2.0.6：APK 原生缓冲与网页画布 1:1 对齐（应用不再比网页更卡）

> 用户反馈「应用里比网页还卡」。排查发现这是 APK 原生渲染独有的架构性浪费：`NativeGLView.applyFixedSize()` 按**物理屏宽度 × 0.8（上限 1920）**猜原生 EGL 缓冲尺寸，而 JS 主画布 backing 分辨率由 `view.dpr = min(密度, 1.4) × 画质 × 场景缩放 × DRS` 决定（如 844 CSS 宽 / dpr2 手机上主画布仅 1182×546，原生缓冲却是 1350×624；在 CSS 宽 800 / dpr3 的手机上主画布约 1120×504，原生缓冲 1920×864，像素面积约 2.9 倍）。原生 GL 仍按 canvas 坐标系 `S cw ch` 拉伸填充整个更大缓冲，既白烧 Mali-G615 填充率（APK 比网页卡），又因为源纹理本就按 1182×546 生成而被放大发糊。网页版只光栅化同一张 1182×546 画布，所以反而更快。另：JS 画布已经包含 Rust DRS 系数（`scenes.scale()` 乘 `drs.scale`），旧版又在原生缓冲上通过 `glSetSurfaceScale` 二次乘 0.85，DRS 被平方成 0.72。

### 31.1 改动清单
1. **JS 上报主画布 backing 尺寸（`src/native_render.js` / `src/core.js`）**：新增 `LVNativeRender.syncSurfaceSize(force)`，读取 `canvas.width/height` 经 `LVNative.glSetViewSize(w,h)` 上报（缓存上次值，仅尺寸变化才过桥，稳态零 JNI）；`createCtx()` 与 `present()` 每帧轻量检查，`core.js resizeView()` 在设置 canvas.width/height 后立即强制同步（初始化、窗口 resize、画质切换、DRS 降档重设画布全覆盖）。
2. **Java 桥与原生 View（`LVNativeBridge.java` / `NativeGLView.java`）**：新增 `@JavascriptInterface glSetViewSize(w,h)` → `NativeGLView.setViewSize()` 存下 `viewW/viewH` 并 post `applyFixedSize()`；`applyFixedSize()` 改为主路径直接使用 `viewW×viewH` 作为 EGL 缓冲（超过 View 尺寸时等比收敛到 View 物理尺寸以内），仅在 JS 尚未上报时保留旧「物理屏 0.8× 估算 + renderScale」回退；1:1 主路径**不再叠加 renderScale**，因为 JS 画布已包含画质/场景/DRS 缩放，避免 DRS 平方二次降清晰度。
3. **版本全链路**：`engine.js` VERSION、`respack.js` VERSION/PACK_FILE、`build.py` PACK_PATH、`tools_build_respack.py`、`ui.js` 公告、`rust/lvengine/src/lib.rs` VERSION **2.0.6** / `version_code=20006`、`Cargo.toml`/`Cargo.lock`、`lvgl_cpp.cpp`、`android/app/build.gradle` versionCode **45** / versionName **2.0.6**、workflow `VERSION_NAME=2.0.6 VERSION_CODE=45`、`respack/lamb-respack-v2.0.6.bin`。

### 31.2 产物与校验值（v2.0.6 / versionCode 45）
- **Rust**：`cargo test --release` **137 passed**；`rust/lvengine.wasm` 209,135 B / md5 `0ac80f9ff0a8d2aea3c9eff0666aa47c` / sha256 `ff5238b5b9812c7c3bd11032c350d3a12509abcf351a6fc7bcdbf958a65b1895`；`liblvengine.so` arm64 622,704 B / armv7 445,056 B；`liblvglcpp.so` arm64 2,400,072 B / armv7 1,571,068 B。
- **预烘焙资源包**：`respack/lamb-respack-v2.0.6.bin` **8,804,796 B** / md5 `7da34b8285c9dba6b1d82ff4133da436` / sha256 `68678f220dfbeb483b58ee53c633090233162af143a471f5eb4a3b3ff31851ab`；584 块，仅 manifest `v` 更新为 2.0.6。
- **单文件 index.html**：**14,384,571 B** / md5 `076a72cf8a559274258421cd207847c9` / sha256 `53a6562da71a26dd623b64ac7c1a0f270850414954122614665e9ccca23f2bbc`；仓库根、Android assets、APK 内 `assets/index.html`、交付目录副本 md5 一致。
- **APK**：`apk/lamb-vespers-v2.0.6.apk` **14,739,356 B** / md5 `20b72f5b72d2a15edf7658853360ae96` / sha256 `4e1e0937701c7a85db41782bab43583f7f0a1f6d1b871c90fd71ae61371cd996`；`aapt`：`com.lambvespers.game` versionName **2.0.6** / versionCode **45** / minSdk 24 / targetSdk 34；`classes.dex` 含 `glSetViewSize`；`apksigner` v2/v3 通过。

### 31.3 验证（无 Android 模拟器、无真机；headless mock + 静态校验）
- **新增 `probe_v206_viewport.py` 7/7 PASS**：启动后 `glSetViewSize` 收到的尺寸等于 `canvas.width×canvas.height`（1182×546）；稳定后 400ms 内 `sizeCalls` 不增长（非每帧 JNI）；画质 low/high/mid 切换后原生缓冲分别 1:1 跟随 523×242 / 1536×710 / 1182×546；窗口 resize 后跟随新 canvas 尺寸；全程无 JS 报错。
- **回归（`tests_v206`）**：`smoke_v163.py` 通过、`test_engine163.py` ALL PASS、`test_engine163_layer.py` ALL PASS、`test_engine163_regress_engine.py` ALL OK、`test_engine163_regress_subsystems.py` ALL PASS、`probe_respack1813.py` FAILS `[]`、`probe_native_gl189.py` FAILS `[]`、`probe_login189.py` 64/64、`probe_pacing188.py` FAILS `[]`、`test_perf164.py` 19/19、`test_pack163.py` 20/20、`probe_v203_pacing_gpu.py` 6/6、`probe_v206_viewport.py` 7/7。
- **说明**：以上为离线/静态/mock 验证，未启动 Android 模拟器；真机天玑 7300 实际帧率需设备体验确认。
