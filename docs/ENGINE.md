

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

## 32. v2.0.7：APK 默认渲染路径直通网页同款 GPU Canvas 管线（应用不再比网页卡）

> 用户反馈 v2.0.6 后「还是卡」，并明确以网页版作为流畅基准（「应用里比网页还卡」）。网页版走的是 WebView/Chromium 硬件加速 Canvas2D（Skia GPU 光栅化）；APK 此前走的是另一条自研管线：JS 记录指令流 → JNI 文本提交 → C++/Rust 独立 EGL/GL 线程 → SurfaceView，再叠一层透明 WebView 合成 HUD。这条管线在部分中端机/系统 WebView 组合上存在额外合成、同步换缓冲与帧节拍开销，成为应用比网页慢的根因。v2.0.7 不再继续猜测性优化该管线，而是让 APK 默认改用与网页**完全相同**的渲染路径，从架构上消除差异；原生 GLES 渲染器保留为可选能力。

### 32.1 改动清单
1. **APK 渲染路径默认改为 WebView Canvas2D（`src/native_render.js`）**：脚本加载时先读轻量偏好键 `lamb_render_pref`（`'canvas'` 默认 / `'native'`）；仅 `'native'` 且 `LVNative.glCapable()` 为真时才接管主画布。`'canvas'` 时提前返回并调用 `glSetVisible(false)` 显式隐藏 NativeGLView，不提交任何 `glFrame`。**Rust 引擎内核 `liblvengine.so` 继续经 JNI 原生运行**（时钟/DRS/物理/碰撞/导航/输入/存档校验等均在 Rust 内核），不启用任何 JS 引擎回退。
2. **Java 壳零开销启动（`MainActivity.java`）**：`NativeGLView` 初始设为 `View.INVISIBLE`，Canvas 模式下不会创建 EGL Surface / 启动 GL 线程；只有页面选择原生 GLES 时由 JS `glSetVisible(true)` 启动。
3. **设置面板新增「APK 渲染路径」（`body.html` / `ui.js` / `core.js`）**：APK 中显示 `WebView Canvas（推荐）` 与 `原生 GLES` 两个选项；切换写入 `SAVE.settings.glRenderer` 与 `lamb_render_pref` 后自动重载生效；网页版隐藏该设置行。`engineInfo` 同步显示 `APK 渲染路径：WebView Canvas2D（与网页同路径）` 或 `原生 GLES（C++ 多线程 / Rust GLES）`。
4. **版本全链路**：`engine.js` VERSION **2.0.7**、`respack.js`、`build.py`、`tools_build_respack.py`、`ui.js` 公告、`lib.rs` VERSION **2.0.7** / `version_code=20007`、`Cargo.toml`/`Cargo.lock`、`lvgl_cpp.cpp` `LVGL_CPP_VERSION 2.0.7`、`build.gradle` versionCode **46** / versionName **2.0.7**、workflow `VERSION_NAME=2.0.7 VERSION_CODE=46`、`respack/lamb-respack-v2.0.7.bin`（仅 manifest `v` 更新，同长度替换）。

### 32.2 产物与校验值（v2.0.7 / versionCode 46）
- **Rust**：`cargo test --release` **137 passed**；`rust/lvengine.wasm` 209,135 B / md5 `6fd758b877bbe829a75e47e8f3e7f228` / sha256 `96330fd169b6cfdf6316d968d7db48f01275d72426b82161fecb4696cefdd40a`；`liblvengine.so` arm64 622,688 B / armv7 445,072 B；`liblvglcpp.so` arm64 2,400,072 B / armv7 1,571,068 B。
- **预烘焙资源包**：`respack/lamb-respack-v2.0.7.bin` **8,804,796 B** / md5 `cd37aa91c4c9a2d155c38a2c2caa7d16` / sha256 `7f55c0b22168aa108204a42a214ecec217fffccb6995305c5493220e4fe99938`；584 块。
- **单文件 index.html**：**14,389,176 B** / md5 `3b1f250de0f68ac78bdf805f813253fd` / sha256 `69c970f7af78f72c3a312c70f2d5d3c27a40e64f92a981135316f43e46ad6faa`；仓库根、Android assets、APK 内 `assets/index.html`、交付目录副本 md5 一致。
- **APK**：`apk/lamb-vespers-v2.0.7.apk` **14,739,356 B** / md5 `200105db77c80df8b5137131a9e2c5a2` / sha256 `10e058f994d9410ea92d5078a243b2e6a04c9dcffc8e50fa4d58f5f241fc25d1`；`aapt`：`com.lambvespers.game` versionName **2.0.7** / versionCode **46** / minSdk 24 / targetSdk 34；`apksigner` v2/v3 通过。

### 32.3 验证（无 Android 模拟器、无真机；headless mock + 静态校验）
- **新增 `probe_v207_renderpath.py` 17/17 PASS**：① APK 默认（无偏好键）：`LVNativeRender.active=false`、未加 `lv-native-gl`、`#game` 可见、零 `glFrame` / 零 `glSetViewSize`、`glSetVisible(false)` 被调用、真实 Canvas2D 绘制（`toDataURL` 1.1MB）、`LVEngine.renderer.backend='canvas2d'`、`engineInfo` 标注 `APK 渲染路径：WebView Canvas2D（与网页同路径）`；② 点击「原生 GLES」：偏好键与设置持久化为 `native` 并自动重载，`lv-native-gl` 接管、画布隐藏、`glSetVisible(true)`、原生 `glFrame` 出帧、缓冲 1:1 等于 canvas backing；③ 点回「WebView Canvas」：回到 Canvas2D、零 `glFrame`、SurfaceView 隐藏；④ 无 LVNative 的网页环境：渲染路径行隐藏、Canvas2D 正常；全程无 JS 报错。
- **回归（`tests_v207`）**：`smoke_v163.py` 通过（40/40 自检，wasm 2.0.7）、`probe_login189.py` 64/64、`probe_respack1813.py` FAILS `[]`、`probe_v206_viewport.py` 7/7（原生命令行模式显式设 `lamb_render_pref=native` 后仍通过）、`probe_native_gl189.py` FAILS `[]`、`probe_v203_pacing_gpu.py` 6/6。
- **说明**：以上为离线/静态/mock 验证，未启动 Android 模拟器；真机实际体验以设备为准。

## 33. v2.0.8：APK 真卡顿根因修复 —— JNI 跨桥风暴清零（APK 流畅度追平网页）

> v2.0.7 把 APK 默认渲染路径换成与网页相同的 WebView Canvas2D 后仍「没有用」。本轮不再猜测渲染层，直接对 APK 特有的 JNI 路径做逐函数计量：**渲染不是瓶颈，真正拖垮 APK 的是玩法热路径上的逐条 JNI 跨桥**。

### 33.1 根因（可复现的调用计数）
- APK 端 `window.LVNative` 存在 → `LVEngine` 走 `jni` 内核；Web 端走内嵌 `lvengine.wasm`（本地函数调用，无跨桥）。
- `combat.js` 警觉羊群逻辑每帧大量调用 `pathClear()` / `hasLOS()`：`updateMind` 每只羊 1 次 `hasLOS`，`updateSpitter` / `snapAim` 每帧 `hasLOS`，`mindSteer` 每只羊 1 次 `pathClear`（丢失视野时最多再 7 次方向试探），`chaseDir` 每只 1 次。
- 浏览器 headless 实测（第一幕 54 只羊全部警觉）：**3.0 秒 3,033 帧里 `LVEngine.query.clear` 被调用 57,547 次（约 320 次/帧，峰值 364 次/帧）**；APK 端每一次都是一次 `@JavascriptInterface` 同步跨桥（6 个 double 入参），单帧数百次跨桥直接把帧率压到 20 以下——这就是「移动时不到 20 帧」「走到门口很卡」「换渲染路径也没用」的共同原因。
- 同类剩余热点：`flowDir()` → `LVEngine.nav.dir()`（Rust navDir）每只羊每帧 1 次跨桥（警觉 43 只羊时约 27 次/帧）；APK 端 WebView 透明背景（Chromium 走带 alpha 离屏层 + SurfaceFlinger 混合）与 v2.0.7 丢失的 APK 常驻 HUD 动画冻结也额外消耗合成帧预算。

### 33.2 改动清单
1. **APK 静态几何 LOS/通道查询本地化（`src/core.js`）**：新增 `LV_QUERY_HOT_LOCAL`（检测 `window.LVNative.queryClear` + `ok()`，或测试注入 `window.__lvQueryLocal=true`）与 `queryLineApi()`；APK 端 `pathClear` / `hasLOS` / `hasLOSNoWalls` / `pathClearFor` 不再走 JNI `query.clear`，改走已有的 JS 空间网格采样（`sgrid` + `solidStaticPad` / `solidStaticNoWallsPad`，13/15px，正是 Rust `query.rs` 对齐的参考语义），**每帧 JNI `queryClear` 从数百次降为 0**；Web 端保持 wasm 精确查询不变；`castPlayerRay` 的射线查询仍由 Rust `query.ray` 执行（每次开枪个位数调用）。
2. **导航方向缓存（`src/core.js`）**：`flowDir()` 在调用 Rust `nav.dir` 前按 8px 子格缓存结果（Rust `nav.dir` 的方向只依赖所在格与流场目标，子格内误差 <2°）；`computeFlow()` / `buildNav()` 递增 `flow.epoch` 使缓存失效；同子格 100 次查询只过桥 1 次，`navDir` 跨桥下降九成以上。
3. **APK WebView 不透明背景（`MainActivity.java` / `LVNativeBridge.java`）**：默认 Canvas 路径下 WebView 背景改为不透明 `#040605`（与页面底色一致，消除透明 WebView 的 alpha 离屏层+整屏混合）；仅当切到原生 GLES（`glSetVisible(true)`）时才在 UI 线程切回透明；`LVNativeBridge` 新增 `webView` 静态引用。
4. **APK 常驻 HUD 动画冻结恢复（`src/native_render.js` / `src/style.css`）**：`native_render.js` 在检测到 `window.LVNative` 时脚本解析期即给 `<html>` 加 `native-app`；`style.css` 将 v1.8.6 的无限 CSS 动画冻结（rec-dot / mini-live / 低弹闪烁 / 闪避就绪 / 开火准星 / 徽章旋转等）与 `backdrop-filter` 禁用规则同时挂到 `html.native-app`（不冻结启动加载页扫描动画）；网页端不添加该类，保持原样。
5. **版本全链路**：`engine.js` VERSION **2.0.8**、`respack.js` VERSION/PACK_FILE、`build.py` PACK_PATH、`tools_build_respack.py`、`ui.js` 公告、`rust/lvengine/src/lib.rs` VERSION **2.0.8** / `version_code=20008`、`Cargo.toml`/`Cargo.lock`、`lvgl_cpp.cpp` `LVGL_CPP_VERSION 2.0.8`、`android/app/build.gradle` versionCode **47** / versionName **2.0.8**、workflow `VERSION_NAME=2.0.8 VERSION_CODE=47`、`respack/lamb-respack-v2.0.8.bin`（仅 manifest `v` 同长度替换）。

### 33.3 产物与校验值（v2.0.8 / versionCode 47）
- **Rust**：`cargo test --release` **137 passed**；`rust/lvengine.wasm` 209,135 B / md5 `4eeb3247079cdb1efe1ea6e14ed3888c5b922dfd5b80eacfc4e6d7207d0abcbc`；`liblvengine.so` arm64 622,688 B / armv7 445,056 B；`liblvglcpp.so` arm64 2,400,072 B / armv7 1,571,068 B。
- **预烘焙资源包**：`respack/lamb-respack-v2.0.8.bin` **8,804,796 B** / md5 `8ba1a035961ce31c815ce83e9cbb5a6f` / sha256 `354b44a94d15a8e4e5cc92f476e3755b2928d3714400a284f7adfae671a96bf9`；584 块。
- **单文件 index.html**：**14,394,290 B** / md5 `c6f869429723ee28e4d1e28492e377d2` / sha256 `c665c4cb162132c7a5c213d1ef40f80eae14d96ba49056ce11c8f1e5d86f2723`；仓库根、Android assets、APK 内 `assets/index.html`、交付目录副本 md5 一致。
- **APK**：`apk/lamb-vespers-v2.0.8.apk` **14,739,356 B** / md5 `9dd2eac2aa90430623699d13d7b90f62` / sha256 `1cc7201945d2d7331d18f53caa7bc8ce775dd42e757d81f321d9350e8e12c8b6`；`aapt`：`com.lambvespers.game` versionName **2.0.8** / versionCode **47** / minSdk 24 / targetSdk 34；`apksigner` v2/v3 通过。

### 33.4 验证（无 Android 模拟器、无真机；headless + 静态校验）
- **新增 `probe_v208_hotpath.py` 18/18 PASS**：① 模拟 APK JNI 环境（`LV_QUERY_HOT_LOCAL=true`）警觉羊群下 150 帧 / 2.55s（58.9fps）`LVEngine.query.clear` 跨桥调用 **0**；随机 400 条线段本地查询与 Rust 精确查询一致率 ≥99%；`flowDir` 同子格 100 次查询只过桥 1 次、不同子格 1 次、`computeFlow` 后正确失效重建；② `window.LVNative` 存在但无 `queryClear` 的降级环境不误关 Rust 查询；③ APK 环境脚本解析期带 `html.native-app`，`.rec-dot` `animationName=none`、`backdrop-filter=none`；网页端无该标记、动画保持 `blink`、保持 wasm 精确查询；全程无 JS 报错。
- **回归（`tests_v208`）**：`smoke_v163.py` 40/40、`test_engine163.py` ALL PASS、`test_engine163_layer.py` ALL PASS、`test_perf164.py` 19/19、`probe_login189.py` 64/64、`probe_v207_renderpath.py` 17/17、`probe_respack1813.py` FAILS `[]`、`probe_native_gl189.py` FAILS `[]`、`probe_v203_pacing_gpu.py` 6/6、`probe_v206_viewport.py` 7/7、`probe_pacing188.py` FAILS `[]`、`test_engine163_regress_engine.py` ALL OK、`test_engine163_regress_subsystems.py` ALL PASS。
- **说明**：以上为离线/静态/headless 验证，未启动 Android 模拟器；真机实际帧率以设备体验为准。


## 34. v2.0.9：基地/港区静态结构层增量平移残影修复（建筑「乱飞」根因清零）

> 用户反馈 v2.0.8 运行中「有时候建筑飞来飞去，直接错乱了」。本轮定位到 Canvas 渲染路径里静态结构层的**同画布透明自拷贝**缺陷并直接修复；不新增玩法、不换渲染路径、不降清晰度、不增显存。

### 34.1 根因
- `LVEngine.layer.drawWorld`（`src/engine.js`）为基地/港区缓存一张**透明底**静态结构层（围墙、门槛、楼梯等；背景另有不透明双缓冲 `hubBgCache`，工作正常）。
- 镜头移动且仍落在缓存边距内时走增量平移：`ctx.drawImage(cv, -kx, -ky)` 同画布自拷贝，再清空并重烘新露出的边带。
- 旧实现用默认 `globalCompositeOperation='source-over'` 做自拷贝：**透明源像素不会覆盖目标旧像素**，本应随平移移走的墙身从透明区域原样透出，新位置又画一份；往返走动多次后多个错位残影叠加，表现为围墙/门楼/楼梯「飞来飞去、画面错乱」。
- 仅当镜头越过缓存边距触发增量平移时才出现、且仅影响该透明底静态层，所以是「有时候」；原生 GL 路径走 `drawTiles`/复合底图，不走此分支。v2.0.7 起 APK 默认走 WebView Canvas2D，因此 APK 同样受影响。

### 34.2 改动清单
1. **`src/engine.js` 增量平移自拷贝改 `copy` 合成**：`ctx.globalAlpha = 1; ctx.globalCompositeOperation = 'copy'; ctx.drawImage(cv, -kx, -ky); ctx.globalCompositeOperation = 'source-over';`。按 Canvas 规范，`copy` 以整张源快照替换目标（透明处也清除）；随后的边带清空/重烘逻辑保持不变，缓存、显存占用、绘制路径与清晰度均不变。
2. **版本全链路提升到 2.0.9**：`engine.js` VERSION、`respack.js` VERSION/PACK_FILE、`build.py` PACK_PATH、`tools_build_respack.py`、`ui.js` 公告（新增 v2.0.9 修复公告）；`rust/lvengine/src/lib.rs` VERSION 2.0.9 / `version_code=20009` / 单测；`Cargo.toml`、`Cargo.lock`；`lvgl_cpp.cpp` `LVGL_CPP_VERSION 2.0.9`；`android/app/build.gradle` versionName 2.0.9 / versionCode **48**；`.github/workflows/build-apk.yml` `VERSION_NAME=2.0.9 VERSION_CODE=48`；`respack/lamb-respack-v2.0.9.bin`（仅 manifest `v` 同长度替换为 2.0.9，payload 与 v2.0.8 逐字节相同）。
3. **回归探针**：新增 `tests_v209/probe_v209_static_shift.py`；`tests_v209` 其余用例由 `tests_v208` 全量复制并升级版本断言。

### 34.3 产物与校验值（v2.0.9 / versionCode 48）
- **Rust**：`cargo test --release` **137 passed**；`rust/lvengine.wasm` 209,135 B / md5 `35a96659976a328ac6b7e92ab19c091a` / sha256 `728be2ff81105bc5b84f80186ec6192b3249288b0cb287ef52eac560d6337ae7`；`liblvengine.so` arm64 622,704 B（sha256 `b86367c3...`）/ armv7 445,072 B（sha256 `0d597724...`）；`liblvglcpp.so` arm64 2,400,072 B / armv7 1,571,068 B。
- **预烘焙资源包**：`respack/lamb-respack-v2.0.9.bin` **8,804,796 B** / md5 `9aa2e41b3aa7a4b5737872bef9581134` / sha256 `37d9487ac27bb88792de46239bf554b7bc8544ea8dc32ece1614e85d389e552f`；584 块，comp `[0,1,2,3]`，payload 与 v2.0.8 逐字节相同。
- **单文件 index.html**：**14,395,406 B** / md5 `656097c80999a0b63bd0274731be587e` / sha256 `fc4f4193276e1dce3ed74a41b71e2690ea681e6f2ca7d2f3fb67584a77d427c9`；仓库根、Android assets、APK 内 `assets/index.html`、交付目录副本 md5 一致。
- **APK**：`apk/lamb-vespers-v2.0.9.apk` **14,739,356 B** / md5 `6dd918e7fbcdc79a9bcd1e9c9d0046a7` / sha256 `424d39316e59e9c497fe7d038a44d833c204356b8ccaa90eee5fbbdb70b6791c`；`aapt`：`com.lambvespers.game` versionName **2.0.9** / versionCode **48** / minSdk 24 / targetSdk 34；`apksigner` v2/v3 通过；APK 内 `assets/index.html` md5 与单文件一致。

### 34.4 验证（无 Android 模拟器、无真机；headless/静态校验）
- **新增 `probe_v209_static_shift.py` 10/10 PASS**：① 透明底最小复现（同画布自拷贝）改 `copy` 后只剩唯一 400px 方块，两次往返平移无残影；② 真实基地静态层随机 150 步相机/缩放/平移对拍全新烘焙 **0 错位、maxPct=0.00%**，增量平移路径真实触发；③ 真实基地行走后缓存与全新烘焙逐像素 0 差异；④ 全流程无 JS 报错。
- **修复前对拍**：同套相机/缩放压力测试中，修正参考坐标后增量平移帧与全新烘焙差异 4.85%~8.05%（150 步内 7 个错位平移帧）；修复后同测试 0 错位。
- **回归（`tests_v209`）**：`smoke_v163.py` 40/40、`test_engine163.py` ALL PASS、`test_engine163_layer.py` ALL PASS（两次重跑通过；用例内关闭 DRS 避免合法整张重烘干扰断言）、`test_perf164.py` 19/19、`probe_v208_hotpath.py` 18/18、`probe_login189.py` 64/64、`probe_respack1813.py` FAILS `[]`、`probe_v206_viewport.py` 7/7、`probe_v207_renderpath.py` 17/17、`probe_native_gl189.py` FAILS `[]`、`probe_pacing188.py` FAILS `[]`、`probe_v203_pacing_gpu.py` 6/6、`test_engine163_regress_engine.py` ALL OK、`test_engine163_regress_subsystems.py` ALL PASS；启动页确认 `LVEngine.version=2.0.9`、资源包 ready/embedded/584 块/2.0.9、wasm native 2.0.9、bootOk。`test_pack163.py` 因缺旧夹具 `/tmp/index_v208_api.html` 未纳入（与 v2.0.8 相同）。
- **性能对照**：v2.0.8 与 v2.0.9 基地行走 `shiftMs` 均约 14ms（3 次平移合计，阈值 <16ms），`copy` 修复未引入性能回退；DRS 触发/锁定/显隐规则仍通过。
- **说明**：以上为离线/静态/headless 验证，未启动 Android 模拟器；真机实际体验以设备为准。

## 35. v2.0.10：南岸自然岸线重构 · 船尾迹 / 永久轮胎印 / 岸路贯通

> 针对用户确认的 5 项南岸问题：岸边水域空气墙、岸线不规则、船行尾迹、车行永久轮胎印（明确“第 4 不要淡出”）、道路断头/错位/宽窄不一。

### 35.1 改动清单
1. **水域判定作用域 bug 修复（`src/world.js`）**：`rimWaterAt` / `rimWalkWaterPush` / `rimVehicleWaterPush` 内部误用了外层 HOMESTEAD 地图的 `const WORLD = { w:4080, h:1960 }`，而外环合图实际尺寸是 `HUB.WORLD { w:14080, h:10240 }`。这使 `x>4010` 的外环水域判定恒假、外海岸步行/车辆限位整段跳过，表现为岸边有看不见的“空气墙”/船卡住不进湖。三处改用 `HUB.WORLD` 后：`waterAt(6190,5820/5600/6100)` 全部正确，湖岸步行停在 `y=lagoonY-shelf`（约 -67px 浅滩），车辆被推回 `lagoonY+10`，外海岸步行限位 `coastY+outerShelf`、车辆 `coastY-8` 生效。
2. **自然不规则岸线与草/沙丘裁水（`src/world.js`）**：南海带岸线以多段缓弯与浅滩沙洲重绘（`lagoonY` 抽样 5608.6~5751.3，起伏 >140px）；`openShorePass` 草循环增加 `rimWaterAt` 与航道（`wy > ly && wy < rimCoastY` 且在航道 x 区间 ±18）跳过，航道水面不再长草；沙丘脊线从整条折线改为沿脊 26px 采样，遇水面/航道 `ce±26`/岸线 `ly+24`/`coast-24` 断成 `dryRuns` 分段绘制，消除横跨航道的假路条带。
3. **船行世界坐标 V 形尾迹（`src/combat.js` / `src/render.js`）**：`updateBoat` 在 `spd>38` 时每移动 ≥16px 写入一个世界坐标尾迹点（含左右偏移、半宽 `hw`、速度缩放 `sc`），最多 72 点，3.2s 无新点清空；`drawBoatWakes` 画左右两条随年龄张开的 V 形轨线（`spread=(hw||24)*0.34 + age*(52+36k)`）、中轴浅色翻浪带与气泡链，并用 `boatWaterAt` 对每个点裁水（船驶出水面尾迹不过岸）。尾迹自然消散约 3 秒。
4. **车辆永久轮胎印（`src/combat.js` / `src/render.js`）**：不再写入会被 56 块淘汰/淡出的 `decalChunks`，改为独立矢量层 `G.tireSegs`：`updateCar` 在 `movingT` 每移动 ≥18px 记录两条后轮线段（后轴 `c.x-fx*42`，轮距 ±20；长跳变 >140px 不连线；上限 20000 段），带 `strong/lw/grv`；正常 `0.62/8.0/0.38`，漂移 `0.78/9.4/0.50`；绘制为 `rgba(14,13,12,α)` 双线 + 中心排水槽 `rgba(78,70,58,grv)`。`render.js` 新增 `drawTireTracks(g,vis)`，按 4 个 bucket 批量描线并按可见区裁剪，在 `paintDecals` 后、`drawPools` 前绘制（仅 `mode==='game' && G.tireSegs.length && !G.interior`）。**不随时间淡出**，仅重开/切图 `resetDecals()` 清空。
5. **岸路/木栈道/汇入口贯通与旧道具清理（`src/world.js`）**：南海带岸路 `lagoonY+104`、木栈道 `lagoonY+32`（宽 50）、社区汇入口与圆盘端头统一衔接；旧 `RIM17` 数据与新岸线冲突项整体迁移到岸路以南干沙区：kiosk `(5150,3120)→(5120,3340)`、删两条旧 land-pier、`rim_chao` `(5420,3200)→(5400,3415)`（世界 8000,6015）、搁浅船 `(2300,3320)→(3100,3460)` / `(5600,3280)→(5600,3460)`、废车/木桩/桶/木箱/拾取物（`shells 7300,3120→7300,3420`）与敌人 `bloater 8350,3430→9050,3500`、`rusher 9400,3280→9400,3370`、`grazer 10400,3260→10400,3360` 等全部避开新建筑/岸路/水面。
6. **版本全链路 2.0.10**：`engine.js` VERSION、`respack.js` VERSION/PACK_FILE、`ui.js` 公告新增 v2.0.10、`build.py` PACK_PATH、`tools_build_respack.py` VERSION/OUT、`rust/lvengine/src/lib.rs` VERSION 2.0.10 / `version_code=20010` / 单测、`Cargo.toml`/`Cargo.lock`、`lvgl_cpp.cpp` `LVGL_CPP_VERSION 2.0.10`、`build.gradle` versionCode **49** / versionName 2.0.10、workflow `VERSION_NAME=2.0.10 VERSION_CODE=49`。
7. **资源包按 v2.0.10 重烘（不能复用 v2.0.9）**：因 `rimPaintTile`/岸线/道路/道具/草/沙丘绘制已变，用 `tools_build_respack.py`（Playwright 调 `window.__lvPackBakeTile`，MAPS `(1,4080,1960),(4,2560,1760),(7,14080,10240)` + 基地静态 LV0..3 合成 `bgc`）全量重烘，仍为 584 块（bg 392 / static 140 / bgc 52）。

### 35.2 产物与校验值（v2.0.10 / versionCode 49）
- **Rust**：`cargo test --release` **137 passed**；`rust/lvengine.wasm` 209,135 B / md5 `8efe89e345272958fe92ac83706563d7` / sha256 `df985dce5122d79388a2d128f82c7262e0a3379a27b643cd0d6ee81f2e5aa122`；`liblvengine.so` arm64 622,704 B（sha256 `e7e400ac...`）/ armv7 445,056 B（sha256 `32756109...`）；`liblvglcpp.so` arm64 2,400,072 B / armv7 1,571,068 B。
- **预烘焙资源包**：`respack/lamb-respack-v2.0.10.bin` **8,969,272 B** / md5 `dfb3f722eae5f03322a924cf7379ca4d` / sha256 `cbc9cd0ebbedbc2667c6e94afc900e33194d12a8e01631d563271efa97036e3a`；584 块，comp `[0,1,2,3]`，按 v2.0.10 世界全量重烘。
- **单文件 index.html**：**14,640,252 B** / md5 `5475e2a19a24581a3d43f83f4bce1e65` / sha256 `1ab91be0c33243bc59fa1a179a0538fda163fa021ba2fe2b2e9845f42ead56c1`；仓库根、Android assets、APK 内 `assets/index.html`、交付目录副本 md5 一致。
- **APK**：`apk/lamb-vespers-v2.0.10.apk` **14,919,580 B** / md5 `da17a826155c1858e593602094dbdb28` / sha256 `e8e4af622d8020ee0fd4d6b4cd2babcbc0da922fc53f43de561f1d7f134f1b97`；`aapt`：`com.lambvespers.game` versionName **2.0.10** / versionCode **49** / minSdk 24 / targetSdk 34；`apksigner` v2/v3 通过。

### 35.3 验证（无 Android 模拟器、无真机；headless/静态校验）
- **新增 `tests_v210/probe_v210.py` 16/16 PASS**：① 内嵌资源包 v2.0.10 `ready/embedded/count=584/bytes=8969272`，启动无 pageerror；② 南岸全部矩形/圆形道具 `wet=0`、压岸路 `road=0`，潮生 NPC (8000,6015) 不落水且离岸路中心 211px；③ 岸线起伏 5608.6~5751.3，浅滩 `lagoonY-10` 不被推回、陆地 `lagoonY+50` 不动、深水推回 `round(lagoonY-shelf)=5643`；④ 步行入湖停在 `y=5642.68 = lagoonY-shelf`；⑤ 船从 (6190,6955) 向北 3.5s 穿弯道进湖 `y=5708, spd=380, wake=61, water=true`；⑥ 沿岸 x=2600..11500（跳过航道口）22 点 `exitBoat()` 全部成功且落脚安全；⑦ 车在岸路行驶写入 `tireSegs=102`，停稳后等待 4.5s 仍 102 段（不淡出）；⑧ 车向湖开被挡在 `lagoonY+9` 外 `inWater=false`；⑨ 全程无 pageerror / console.error。
- **`tests_v210/probe_v210_static_shift.py` 10/10 PASS**（继承 v2.0.9 静态结构层 `copy` 修复回归）：透明底最小复现唯一结果、真实基地随机 150 步对拍 0 错位、行走后与全新烘焙 0 差异。
- **视觉复核（Playwright 截图）**：资源包开启（embedded）与 `?pack=off` 两条路径分别截图旧 kiosk / 旧 pier / 旧 wreck 8200 等点，确认小卖亭/潮生/搁浅船均位于岸路以南干沙、旧栈桥已消失且新瓦片与运行时一致；航道口、沙丘脊线遇水断开、草不长在水面、船行 V 形尾迹与永久轮胎印均已出图核对。
- **说明**：headless 无头 Chromium + 静态检查验证，未启动 Android 模拟器；真机实际体验以设备为准。

## 36. v2.0.11：全路网“空气墙”清零（望潮大桥桥下穿行缺口 · 落日镇巷口 · 压路道具）

> 用户反馈「出不去道路，有空气墙」→「是所有路都有空气墙」。本轮把外环路网逐条做步行/车辆中心线精确扫描，把压在路上的建筑、道具、护栏、桥头吸附与过短支路全部处理干净，不新增玩法、不降清晰度。

### 36.1 根因（全路网扫描定位）
1. **望潮大桥护栏横挡海岸路**：`TIDE_RECTS` 两条 26px 宽桥栏沿桥长直通，正好切断海岸路（y≈5757→5713 穿桥段）；同时桥头 `tideCarClamp()` 对桥面走廊 150px 内车辆吸附到桥沿、`tideClamp()` 对 49px 内行人吸附——车在岸路 (4410,5760) 被瞬间右推 142px，即使护栏开缺口也靠近不了。
2. **桥面穿越带与碰撞不同源**：只开护栏缺口没有路面过渡，视觉上仍像撞墙。
3. **落日镇连接段压在建筑/道具上**：北连接段穿过餐车 `diner` 与棚屋 `shed`，南连接段穿过广告牌 `billboard` 与 `shed`，南街被木箱木桶挡住；东西街东端伸到 x14080 顶进世界墙 x14060，车辆没有掉头缓冲。
4. **其余道路阻挡**：松涛林场 x1120 穿过棚屋、木箱、木桶；北岭主路压 `rock`；西侧风车岭乡道贴基地西外墙（x2040，车转弯刮墙）、支线穿 `mill` 与 `cart`；东丘巡林道被草捆、松树压住；采石场支路与 6 条海岸支路终点直顶建筑/沉船（车头碰撞圆 46+29px 过不去）。

### 36.2 改动清单（`src/world.js`，16 处、+92 行）
1. **桥栏缺口 + 桥面穿行带**：新增 `tideCrossGap(side)`，取 `rimLagoonY(side?4947:4513)+104` 为心、净宽 92px 切开两段石护栏；`paintTideBridgeDeck` 在护栏绘制后按岸线曲线铺半宽 46→9 的多层沙路带、±13 车辙、±27 虚线边线、x4496/4964 钢压条与 4 根 26×12 黄黑警示柱，视觉与碰撞同源。
2. **桥头吸附修复**：`tideClamp(ent,r)` 与 `tideCarClamp(x,y)` 在海岸路穿越带（y 5550..5980、x 4350..5120）直接返回 `false / null`，不再把桥外岸路上的人车吸到桥面走廊；桥面/岛面约束其余范围不变。
3. **落日镇道路与巷口**：东西街东端 14080→14030→13955（离世界墙留车头余量）；南北连接段改走建筑间真实巷子：北 `x=12780 / 13590`（y 3280→3778），南 `x=12820 / 13765`（y 4102→4490）；`OPEN_JUNCTIONS` 四个 patchOnly 点同步，`openTownDecor` 人行道断口按南北街分开。
4. **建筑/道具挪位**：`diner`→10300、`garage`→10600、`shed`→11060；`billboard`→(10280,1546)；木箱/木桶/松树、RIM14 棚屋与岩石、RIM15 木车、OPEN_EXTRA 棚屋/木箱/木桶/风车/草捆等挪到路边安全区；`wreckboat`（世界 11300,5950）→(11680,5940) 移出 spur11200。
5. **支路/乡道让出车身余量**：采石场支线终点 y760→840；西侧乡道绕基地西墙西移（[1995,2980]→[1993,2980]、[2010,3400]→[1982,3380]），短支线起点西移到 x1960；海岸短支路 1560→y5890、5350→6000、10420→5925、12680→6120，crate 11200 支路旁木箱 (11160,6040)→(11300,6030)。
6. **版本全链路 2.0.11**：`engine.js` VERSION、`respack.js` VERSION/PACK_FILE、`ui.js` 公告新增 v2.0.11、`build.py` PACK_PATH、`tools_build_respack.py` VERSION/OUT、`rust/lvengine/src/lib.rs` VERSION 2.0.11 / `version_code=20011` / 单测、`Cargo.toml` / `Cargo.lock`、`lvgl_cpp.cpp` `LVGL_CPP_VERSION 2.0.11`、`build.gradle` versionCode **50** / versionName 2.0.11、workflow `VERSION_NAME=2.0.11 VERSION_CODE=50`。
7. **资源包按 v2.0.11 全量重烘**：桥面穿越带、落日镇巷口、挪位后的建筑/道具与支路均改变外环底图，用 `tools_build_respack.py` 重烘 584 块（bg 392 / static 140 / bgc 52）；不能复用 v2.0.10。

### 36.3 产物与校验值（v2.0.11 / versionCode 50）
- **Rust**：`cargo test --release` **137 passed**；`rust/lvengine.wasm` 209,135 B / md5 `66884ebd315857028ec259f5539a2046` / sha256 `077ec11dc136af238e5dfd2d849c2f3ada2501bdad2ab26510a4634b0905ed17`；`liblvengine.so` arm64 622,688 B / armv7 445,056 B；`liblvglcpp.so` arm64 2,400,072 B / armv7 1,571,068 B。
- **预烘焙资源包**：`respack/lamb-respack-v2.0.11.bin` **8,975,731 B** / md5 `b58b2b43b5fe224d690f00f4a0b5232d` / sha256 `d7da6f3f0ca4d8548c5a812db4c0a6f902a3f3aa9c31be1501b20635cc5515fe`；584 块，comp `[0,1,2,3]`。
- **单文件 index.html**：**14,652,699 B** / md5 `9462f9e1710503153a31480b2754432a` / sha256 `adff573aefbdd2ee136764283e0c7d497eb7baf70221ad154f50c571f0b66a07`；仓库根、Android assets、APK 内 `assets/index.html`、交付目录副本 md5 一致。
- **APK**：`apk/lamb-vespers-v2.0.11.apk` **14,919,580 B** / md5 `6ac747b0203d036149602a7d96ad73e9` / sha256 `65aa93898568b40837eeba4c607412c9ea8e1a3ca7ad204c948ea09042a37d`；`aapt2`：`com.lambvespers.game` versionName **2.0.11** / versionCode **50** / minSdk 24 / targetSdk 34；`apksigner` v2/v3 通过。

### 36.4 验证（无 Android 模拟器、无真机；headless/静态校验）
- **新增 `tests_v211/probe_v211_roads.py` 9/9 PASS**：① 正式单文件启动 `LVEngine.version=2.0.11`、内嵌资源包 `version=2.0.11 / embedded / 584 块 / 8,975,731 B`；② `tideCarClamp` 在穿越带 6 点全部返回 `null`；③ 全路网步行中心线（16 条主路 + 2 段海岸路 + 8 条海岸支路 = 26 条线 / 9,243 采样）**0 阻挡**；④ 全路网车辆中心线（4,221 采样）**0 阻挡**；⑤ 真实 `updateCar` 驾驶连续穿越桥下缺口：西→东（4250→5867，182 步，maxStep 9.3，minSpd 270）与东→西（5200→4271，108 步，maxStep 9.3，minSpd 270）均通过；⑥ 全程无 pageerror。
- **回归 `tests_v211/probe_v210.py` 16/16 PASS**（内嵌资源包 v2.0.11、南岸道具 0 压水 0 压路、浅滩涉水/深水限位、船穿航道留尾迹、沿岸 22 点可下船、轮胎印 4.5s 不淡出、车不入水）。
- **回归 `tests_v211/probe_v210_static_shift.py` 10/10 PASS**（静态结构层 `copy` 平移无残影）。
- **核心冒烟 `smoke_v163.py`**：`selftest total=40 ok=40 overall=True`，wasm 内核 `v2.0.11`，第一幕 ~59.8fps，无 JS 报错。旧版登录探针 60/64，4 项失败均为断言写死旧版本号 1.8.9.10809 / v1.8.9 的文案，非功能回归。
- **视觉复核**：截取望潮大桥桥中穿越带、落日镇 x12780 / x12820 巷口、南岸航道口等现场，沙路带/车辙/黄黑警示柱、巷口路缘与斑马线、航道浮标均正常显示。
- **说明**：以上为 headless Chromium + 静态检查验证，未启动 Android 模拟器；真机实际体验以设备为准。
