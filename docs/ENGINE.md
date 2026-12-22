# LVEngine v1.4.0 —— 商用引擎技术文档

> LVEngine 是《血羔晚祷 · LAMB VESPERS》背后的**自研 2D 游戏引擎**。内核用 Rust 编写（零 unsafe 依赖、std only，Android 侧仅加 `jni` crate），经两条桥同时服务两种运行载体：
> - **Web / WebView**：`wasm32-unknown-unknown` → `lvengine.wasm`（内嵌进 `index.html`，base64 单文件零外部请求）
> - **Android**：`aarch64-linux-android` / `armv7-linux-androideabi` → `liblvengine.so`（经 JNI 暴露给 `LVNativeBridge.java`，注入 `window.LVNative`）
>
> 同一份 Rust 源码、同一套 API、同一套自检；**没有任何 JS 兜底实现**（原生内核缺失时引擎直接拒绝启动并显示 `LVENGINE · RUST CORE REQUIRED` 提示层）。

---

## 1. 架构总览

```
┌───────────────────────────── 游戏层（与引擎解耦，只通过 LVEngine.* 调用） ─────────────────────────────┐
│  core.js（地图/碰撞/导航调用）   combat.js（摄像机/震屏/战斗）   render.js（消费摄像机输出）   ui.js（键位/摇杆） │
└───────────────────────────────────────────┬───────────────────────────────────────────────────────────┘
                                            │  window.LVEngine  (src/engine.js · 门面 + 模块注册表 + 双桥适配)
                     ┌──────────────────────┴──────────────────────┐
                     │            LVNativeBridge.java              │  Android WebView @JavascriptInterface（63 个方法）
                     └──────────────────────┬──────────────────────┘
              ┌─────────────────────────────┴─────────────────────────────┐
              │   lvengine.wasm（WebView 内嵌）     liblvengine.so（JNI，2 ABI）│
              └─────────────────────────────┬─────────────────────────────┘
                                            │  同一份 Rust 内核（rust/lvengine，78 项单测）
  time / drs / pacing / profiler / scenes / rng / hash / query / nav / camera / input / engine 状态机 / JSON 协议
```

## 2. 模块清单（`LVEngine.modules()` 共 13 个）

| 模块 | 版本 | 说明 |
| --- | --- | --- |
| `core` | 1.0 | 模块注册表 `define/get/modules`、事件总线 `on/off/emit`（场景切换广播 `scene:change`）、`available/core/nativeKind/nativeVersion` |
| `loop` | 1.0 | 固定时间步 1/60s（最多 4 子步，持续掉帧时自适应 2 子步）、30/45/60/120 帧率上限节流、`update → render → present` 三阶段 |
| `time` | 1.0 | 引擎时钟 / fps / 帧号 / 帧时间统计（内核计算，JS 只读） |
| `scenes` | 1.0 | 11 个场景（`attract / chapter / base / road / interior / paused / boat / evac3d / dead / over / boot`），`gameplay` 标记决定 DRS 是否生效 |
| `drs` | 1.2 | 动态分辨率状态机：30 帧窗口三判据（工时 / 帧间隔 / 掉帧）→ −0.08 或 +0.04，冷却与退避 |
| `renderer` | 1.0 | 双后端合成（WebGL 胶片后期 / Canvas2D+CSS 后期），`auto` 按设备探测与学习记忆选择 |
| `profiler` | 1.0 | 分阶段 EMA 耗时、最近 180 帧遥测（avg/p95/p99/1%low/hitch）、性能浮层 `overlay(true)` |
| `storage` | 1.3.7 | 存档信封 `{lv,sum,len,data}` + Rust CRC32 校验 + 备份槽自愈 + 旧裸 JSON 兼容 |
| `rng` | 1.3.6 | Rust SplitMix64 随机源（`seed/next/range/int/chance/pick/stats`），震屏/粒子等消费 |
| `cull` | 1.3.6 | 视野裁剪管理器（`begin/test/end`，逐帧 tested/visible/culled 统计） |
| `spatial` | 1.3.6 | 均匀空间网格（碰撞宽相位，`Grid(cell,maxPad,w,h)`） |
| `assets` | 1.3.6 | 离屏画布登记（按组统计张数/像素/估算内存） |
| `query` | 1.3.8 | 碰撞查询（Rust 均匀网格宽相位 + 精确线段通道 `clear` / 射线 `ray`） |
| `nav` | **1.4.0** | 导航流场（网格烘焙 / 8 邻域 BFS / 有界搜索 / 3 步前瞻方向） |
| `camera` | **1.4.0** | 2D 摄像机（指数跟随 / 边界钳制 / trauma 震屏 / 冲击缩放） |
| `input` | **1.4.0** | 输入映射（动作-键位独占绑定 / 按下-松开边沿 / 摇杆死区与曲线整形） |

> `LVEngine.selftest()` 共 **27** 项（Rust 侧 11 项 + 原生内核 1 项 + 引擎子系统 15 项），`LVEngine.info()` 返回完整快照。

## 3. Rust 内核（`rust/lvengine`）

| 文件 | 职责 | 关键常量 |
| --- | --- | --- |
| `lib.rs` | 版本（`VERSION = "1.4.0"`、`version_code() = 10400`）、模块导出 | — |
| `engine.rs` | 每帧状态机 + 子系统聚合 + 全部 JSON 协议（`overlay_json / info_json / selftest_json` 等） | — |
| `time.rs` | 固定步时钟 + 帧率上限截止时刻累加器 | `STEP = 1/60`、`MAX_STEPS 4` |
| `drs.rs` | 动态分辨率状态机 | `MIN 0.55 / MAX 1.0`、窗口 30 帧 |
| `pacing.rs` | 180 帧环形缓冲遥测 | `N = 180` |
| `profiler.rs` | 分阶段 EMA | `K = 0.08` |
| `scenes.rs` | 场景表 | 11 个场景 |
| `rng.rs` | SplitMix64 | 64 bit 状态 |
| `hash.rs` | CRC32（IEEE） | 标准向量 `123456789 → cbf43926` |
| `query.rs` | 碰撞查询宽相位 + 精确测试 | `MAX_COLLIDERS 4096`、`MAX_CELLS 262144` |
| `nav.rs` | 导航流场 | `MAX_NAV_CELLS 524288`、`NEAREST_R 5`、`FOCUS_NONE -9999` |
| `camera.rs` | 2D 摄像机 | `FOLLOW_K 6.5`、`TRAUMA_MAX 1.8`、`PUNCH_MAX 1.6`、`SHAKE_PX 15`、`PUNCH_ZOOM 0.027` |
| `input.rs` | 输入映射 | `MAX_ACTIONS 24`、`MAX_KEYS 32`、`DEFAULT_DZ 0.16`、`DEFAULT_CURVE 1.25` |
| `wasm_api.rs` | wasm C ABI（`lv_*` 导出 + `lv_call(op)` JSON 通道） | 内嵌 b64 ≈ 157 KB |
| `jni_api.rs` | 62 个 `Java_com_lambvespers_game_LVNativeBridge_native*` | — |

## 4. v1.4.0 新子系统 API 参考（JS 门面）

### 4.1 `LVEngine.nav` —— 导航流场

```js
LVEngine.nav.build({ cell: 32, pad: 14, w, h })  // 上传当前查询世界的碰撞体烘焙网格 → 阻挡格数；非法参数 → -1（并复位未就绪）
LVEngine.nav.ready()                              // 是否就绪
LVEngine.nav.flow(tx, ty, maxD)                   // 以 (tx,ty) 为目标做 8 邻域 BFS（maxD<=0 不限）→ 本轮访问格数
LVEngine.nav.dir(x, y)                            // 3 步前瞻下坡方向 {x,y}（单位向量）；无更低格回退指向焦点
LVEngine.nav.blockedAt(cx, cy)                    // 格是否阻挡（越界=1）
LVEngine.nav.distAt(cx, cy)                       // 格到目标的步数（越界/未达=-1）
LVEngine.nav.focusX() / focusY()
LVEngine.nav.dumpGrid() / dumpFlow()              // 调试/对拍：'w;' 行自顶向下 0/1；'d;' 距离矩阵
LVEngine.nav.stats()                              // 内核 JSON + { js:{built,flows,dirs}, readyJs, cells, blocked, free, visited }
```

语义要点：
- **烘焙**：逐碰撞体把「外扩 pad 后的包围盒」覆盖到的格子做**格心精确判定**（矩形 pad≤0 闭集、pad>0 欧氏距离 < pad；圆 dist < r+pad）；8 邻域对角穿角禁止（两侧正交格任一阻挡则不可走）。
- **有界流场**：`maxD` 限制扩散半径，只复位上轮流过的格子；基地合图（14080×10240，440×320 格）用 `maxD = 56`，兼顾 320 个 AI 的距离感知与每次重算耗时。
- **阻挡目标**：目标格阻挡时在 5 格方形邻域内取平方距离最小的自由格作为源点。
- **接入**：`core.js : buildNav() / computeFlow() / flowDir()`；`navBlocked / navNeigh / flow.dist` 不再由 JS 生成。

### 4.2 `LVEngine.camera` —— 2D 摄像机

```js
LVEngine.camera.configure(vw, vh, w, h)  // 视口与世界尺寸（相同配置重复调用不重复过桥）→ 1/0
LVEngine.camera.snap(x, y)               // 瞬移落位（不钳制）
LVEngine.camera.step(dt, tx, ty)         // 一帧：钳制目标 → 指数跟随 → trauma/punch 衰减 → 随机偏移 → JSON { x,y,ox,oy,trauma,punch,zoom,steps }
LVEngine.camera.shake(v)                 // trauma = min(1.8, trauma + v)
LVEngine.camera.punch(v)                 // punch  = min(1.6, punch + v)
LVEngine.camera.reset()                  // 清 trauma/punch/偏移
LVEngine.camera.zoom()                   // 1 + punch * 0.027
LVEngine.camera.stats()                  // { configured, vw,vh,w,h, x,y, ox,oy,trauma,punch,zoom, steps, snaps, shakes, punches, js }
```

语义要点：
- **跟随**：`k = 1 − e^(−6.5·dt)`；`x += (clamp(tx) − x)·k`；目标钳制 `[vw/2, w − vw/2]`，视口大于世界时强制居中。
- **震屏**：每帧 `trauma −= dt·(1.9 + 2.3·trauma)`；`trauma > 0` 时用**引擎随机源**各抽一次 `ox/oy = (next·2 − 1)·trauma·15px`，归零帧不抽样、偏移清零。
- **冲击**：`punch *= e^(−8·dt)`，`zoom = 1 + 0.027·punch`。
- **健壮性**：非有限 `dt/tx/ty`、负震屏等全部安全忽略。
- **接入**：`combat.js : updateCamera(dt)` 检测外部改坐标差量 `|cam − G._camX| > 0.01` 时先 `snap`，再 `step` 并回写 `cam.x/y`、`G.shake/punch/_camOx/_camOy/_camZoom/_camEngine`；`addShake/addPunch/shakeAtLeast/punchAtLeast` 同步写内核；`render.js` 震屏偏移与缩放读取 `G._camOx/_camOy/_camZoom`。

### 4.3 `LVEngine.input` —— 输入映射

```js
LVEngine.input.bind(action, code, append) // 绑定（同键从其它动作独占移除；append=false 先清空本动作）；1 新增 / 0 已含 / -1 失败
LVEngine.input.unbind(action)             // 清空动作键位
LVEngine.input.clearBindings()            // 清空全部键位（动作保留）
LVEngine.input.keyDown(code) / keyUp(code) // 物理键事件（重复按下不产生新边沿；未绑定键不占槽）
LVEngine.input.endFrame()                 // 每帧末清边沿（loop._tickNative 自动调用）
LVEngine.input.down/pressed/released(action) // 动作级查询（bool）
LVEngine.input.stick(x, y, dz, curve)     // 摇杆整形 → { x, y, len }（屏幕 y 向下 → 游戏 y 向上；死区 + 幂曲线 + 钳单位圆）
LVEngine.input.clear()                    // 清空所有按住键（窗口失焦 / 暂停时调用）
LVEngine.input.stats()                    // { actions:[{name,keys,down,pressed,released}], keysDown, stick, bound, keys, maxActions, maxKeys, dz, curve, js }
```

- 游戏键位表 `SETTINGS.keys` 经 `syncKeybindsToEngine()`（`setKeybind / resetKeybinds` 末尾自动调用）序列化为 12 动作 / 13 键位；`keyActDown/actPressed/actReleased` 读内核；左摇杆（`bindStick.setFrom`）调 `input.stick(…, 0.16, 1.25)`。

## 5. 双桥对照

| 通道 | Web（wasm） | Android（JNI） | 说明 |
| --- | --- | --- | --- |
| 状态/JSON | `lv_call(op 18/19/20)` + `lv_out_*` | `nativeNavStats / nativeCamStats / nativeInputStats` | 字符串取回经 OUT 缓冲 |
| nav | `lv_nav_build / flow / dir / dir_x / dir_y / blocked_at / dist_at / focus_x / focus_y / dump_grid / dump_flow / stats` | `nativeNavBuild / NavFlow / NavDir / NavDirX / NavDirY / NavBlockedAt / NavDistAt / NavStats / NavFocusX / NavFocusY` | `dir` 方向打包成 i32（高 16 位 x、低 16 位 y，各 `round(v·32767)` 补码；精度 ±1/32767 ≈ 3e-5） |
| camera | `lv_cam_configure / snap / reset / shake / punch / step / stats / zoom` | `nativeCamConfigure / CamSnap / CamReset / CamShake / CamPunch / CamStep / CamStats / CamZoom` | `step` 返回 JSON |
| input | `lv_input_bind(len_a, len_c, append) / unbind / key_down / key_up / clear / end_frame / down / pressed / released / clear_bindings / stats / stick / stick_x / stick_y / stick_len` | `nativeInputBind(String,String,int) / …` | wasm 侧字符串经 `INBUF`（`lv_in_ptr`）传入 |

## 6. 构建与测试（完整链路）

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cd rust/lvengine && cargo test --release            # Rust 单测 78 项
cd ../.. && bash rust/build_wasm.sh                  # → rust/lvengine.wasm (~118 KB)
ANDROID_HOME=/path/to/android-sdk bash rust/build_android.sh   # → jniLibs/<abi>/liblvengine.so
python3 build.py                                     # → index.html（内嵌 wasm b64 ≈ 157 KB）
ANDROID_HOME=... VERSION_NAME=1.4.0 VERSION_CODE=15 bash android/tools/build_apk.sh
```

测试资产（Playwright 真实页面）：
- `tests_v140/test_engine140.py` —— 专项 47 项：启动/模块/自检 27 项、nav 合成世界与 JS 参照逐格/逐点对拍、camera 解析解与震屏/冲击、input 绑定/边沿/摇杆、真实键盘与改键、第一幕与基地合图流场/摄像机接管、震屏/受伤/传送、帧率。
- `tests_v140/test_engine140_regress_engine.py` —— 内核只由 Rust 执行、无 JS 引擎实现、帧率上限、DRS、浮层、无内核环境门禁。
- `tests_v140/test_engine140_regress_subsystems.py` —— cull / spatial / assets / rng / storage 回归。

## 7. 性能基线（headless Chromium / SwiftShader，1440×900）

| 场景 | 帧率 | 说明 |
| --- | --- | --- |
| 大厅序幕 | 58–60 fps | 静态世界一次烘焙 + 整数像素直贴 |
| 第一幕（128×62 导航网格） | ~60 fps | `updateFlow` 一次 wasm 调用，CPU 耗时 < 0.1 ms |
| 基地合图（440×320 网格，有界 56 格流场） | 59–60 fps | 访问格 ~2.8k / 次；渲染裁剪 338/360 |

## 8. 版本记录（引擎线）

| 版本 | 内容 |
| --- | --- |
| 1.0.0–1.0.x | 模块注册表、事件总线、固定步主循环、场景、双后端渲染、Profiler |
| 1.1–1.2 | 场景级渲染缩放、DRS 动态分辨率、帧时间遥测 |
| 1.3.0 | Rust 内核 crate（`lvengine.wasm` + `liblvengine.so`），`LVNativeBridge` 注入 |
| 1.3.1 | 删除 JS 引擎回退：内核只由 Rust 执行，缺失时门禁提示 |
| 1.3.2–1.3.5 | 移动端掉帧治理、大厅短宽屏适配、视野裁剪（看不到不渲染） |
| 1.3.6 | `cull / spatial / assets / rng` 四子系统；rng.rs SplitMix64 |
| 1.3.7 | 存档服务：Rust CRC32 + 信封 + 备份槽自愈 |
| 1.3.8 | 碰撞查询：Rust 均匀网格宽相位 + 精确线段通道/射线；自检 21 项；单测 53 |
| **1.4.0** | **导航流场 / 2D 摄像机 / 输入映射三子系统；JNI 62 导出；wasm 35 新导出；自检 27 项；单测 78** |

## 9. 商用与兼容说明

- **许可**：LVEngine 为《血羔晚祷 · LAMB VESPERS》项目自研引擎，源码随本仓库分发；Rust 内核仅依赖 `std`（Android 侧额外依赖 `jni` crate，Apache-2.0/MIT）。
- **确定性**：Rust 端全部计算不使用浮点平台差异敏感路径以外的外部状态；`rng` 固定种子序列可复现；`camera` 的随机偏移由引擎 `rng` 驱动。
- **内存上限**：`query` 4096 碰撞体 / 262144 格；`nav` 524288 格（单格 32px 对应世界 ≤ 约 23000×23000）；`input` 24 动作 × 32 键。
- **安全**：JS 侧无 `eval`；wasm/JNI 入力字符串走长度前缀的 UTF-8 缓冲；所有外部 JSON 输出由内核序列化（字符串做转义）。
- **平台**：Android 7.0+（arm64-v8a / armeabi-v7a）；Web 端需支持 WebAssembly 的现代浏览器或 Android WebView（Chrome 57+）。
