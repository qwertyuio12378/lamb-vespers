# LVEngine v1.7.0 —— 商用引擎技术文档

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
                     │            LVNativeBridge.java              │  Android WebView @JavascriptInterface（133 个方法）
                     └──────────────────────┬──────────────────────┘
              ┌─────────────────────────────┴─────────────────────────────┐
              │   lvengine.wasm（WebView 内嵌）     liblvengine.so（JNI，2 ABI）│
              └─────────────────────────────┬─────────────────────────────┘
                                            │  同一份 Rust 内核（rust/lvengine，131 项单测）
  time / drs / pacing / profiler / scenes / rng / hash / query / nav(流场+A*) / camera / input / anim / physics / noise / steer / fsm / engine 状态机 / JSON 协议
```

## 2. 模块清单（`LVEngine.modules()` 共 19 个）

| 模块 | 版本 | 说明 |
| --- | --- | --- |
| `core` | 1.0 | 模块注册表 `define/get/modules`、事件总线 `on/off/emit`（场景切换广播 `scene:change`）、`available/core/nativeKind/nativeVersion` |
| `loop` | 1.0 | 固定时间步 1/60s（最多 4 子步，持续掉帧时自适应 2 子步）、30/45/60/120 帧率上限节流、`update → render → present` 三阶段 |
| `time` | 1.0 | 引擎时钟 / fps / 帧号 / 帧时间统计（内核计算，JS 只读） |
| `scenes` | 1.0 | 11 个场景（`attract / chapter / base / road / interior / paused / boat / evac3d / dead / over / boot`），`gameplay` 标记决定 DRS 是否生效 |
| `drs` | 1.2 | 动态分辨率状态机：30 帧窗口三判据（工时 / 帧间隔 / 掉帧）→ −0.08 或 +0.04，冷却与退避 |
| `renderer` | 1.0 | 双后端合成（WebGL 胶片后期 / Canvas2D+CSS 后期），`auto` 按设备探测与学习记忆选择；v1.6.3 画质「流畅」（`fxLevel=0`）时 2D 合成跳过每帧整屏胶片后期层（保留受伤/酸液反馈） |
| `profiler` | 1.0 | 分阶段 EMA 耗时、最近 180 帧遥测（avg/p95/p99/1%low/hitch）、性能浮层 `overlay(true)` |
| `storage` | 1.3.7 | 存档信封 `{lv,sum,len,data}` + Rust CRC32 校验 + 备份槽自愈 + 旧裸 JSON 兼容 |
| `rng` | 1.3.6 | Rust SplitMix64 随机源（`seed/next/range/int/chance/pick/stats`），震屏/粒子等消费 |
| `cull` | 1.3.6 | 视野裁剪管理器（`begin/test/end`，逐帧 tested/visible/culled 统计） |
| `spatial` | 1.3.6 | 均匀空间网格（碰撞宽相位，`Grid(cell,maxPad,w,h)`） |
| `assets` | 1.3.6 | 离屏画布登记（按组统计张数/像素/估算内存） |
| `query` | 1.3.8 | 碰撞查询（Rust 均匀网格宽相位 + 精确线段通道 `clear` / 射线 `ray`） |
| `nav` | **1.5.0** | 导航流场（网格烘焙 / 8 邻域 BFS / 有界搜索 / 3 步前瞻方向）+ **A* 网格寻路**（`findPath / pathStats`） |
| `camera` | **1.4.0** | 2D 摄像机（指数跟随 / 边界钳制 / trauma 震屏 / 冲击缩放） |
| `input` | **1.6.5** | **2D 渲染操作数削减 80%：通用精灵缓存（`_sprCache` ≤140 / `bakeSprite` / `drawSpr`）覆盖玩家/掉落物/NPC/设施/车辆/船/羊/角楼/改装台/机炮；标准画质不再逐帧叠整屏胶片后期层（仅撤离或 `fxLevel≥2`）；小地图节流 0.18s；Rust 1.6.5（version_code 10605），单测 131、wasm 205173 B、JNI 129 不变；`tests_v165` 全套通过** |
| **1.6.3** | 输入映射（动作-键位独占绑定 / 按下-松开边沿 / 摇杆死区与曲线整形）；v1.6.3 打包副本：`tickPack` 随帧下发 32 位 down/pressed/released 位掩码快照（`_snap`），`inputStickPack` 单次过桥整形 |
| 1.6.5 | 2D 渲染操作数削减 80%：通用精灵缓存（玩家/掉落物/NPC/设施/车/船/羊/角楼/改装台/机炮）、标准画质跳过整屏胶片后期合成、小地图 0.18s；canvas ops 基地 2400→486 / 第一幕 1800→350；CPU×8 55.2/59.0/59.2fps；wasm 205173 B、单测 131、自检 40 |
| **1.7.0** | **APK 原生 GLES2 渲染器**：Rust 自研 GLES2 管线（模板填充/渐变 LUT/描边/纹理/裁剪/混合/EGL 线程）+ JS Canvas2D 记录代理 `native_render.js` + Java `NativeGLView` SurfaceView/透明 WebView 合成；撤离 3D 过场与 GL 异常自动回退真实 Canvas2D；JNI 导出 139（+10）；两 ABI .so 链接 EGL/GLESv2/android/log；基地/第一幕捕获帧离屏渲染与 Canvas2D 参考视觉一致；网页版保持原渲染 |
| **1.6.6** | **渲染/合成再减负**：火舌/微粒/NPC 名牌/吊挂物/室内门/改装台箭头精灵化；小地图静态地名入概览 + 扫描线贴图 + 门线/拾取物/NPC/羊群合批（单次 229→110 ops，节流 0.24s）；触屏模式全组件关闭 `backdrop-filter`、隐藏 `.fx`；opfn ops/帧 base_move 448→290（-35%）、ch1_idle 355→217（-39%）；wasm 205173 B、单测 131、JNI 129 不变；`tests_v166` 通过 |
| `anim` | **1.5.0** | 补间动画（512 容量 Tween 池 / 14 种缓动 / delay / yoyo / loop / 分组取消） |
| `physics` | **1.5.0** | 运动学圆体碰撞求解（≤7px 子步 / 2 遍顺序推出 / 边界钳制 / 最深穿透探测） |
| `noise` | **1.6.0** | 程序化噪声（Rust `noise.rs`）：value / Perlin / fBm / ridged / billow / Worley |
| `steer` | **1.6.1** | 转向与群集（Rust `steer.rs`）：512 智能体池 / 八种行为位掩码；v1.6.1 全缓冲复用（0 分配）+ 稠密均匀网格宽相位（密度阈值 8% · `gridSteps`） |
| `fsm` | **1.6.0** | 有限状态机（Rust `fsm.rs`）：16 台 × 32 状态 × 128 转移 × 16 变量 / 事件 / 每帧守卫 / 超时 |
| `layer` | **1.6.2** | 离屏图层缓存 + **增量平移**（`drawWorld(g,{key,cw,ch,pad,maxPx},bake)` 设备像素 1:1 直贴；v1.6.2 视口将出边距时整像素自拷贝平移 + 只重烘露出条带，`shifts/strips/shiftMs/lastShiftMs` 统计；`invalidate/dispose/stats`）|

> v1.6.1 起提供三条**零 JSON 快路径**（`camera.fast` / `input.fast` / `tickFast`）与 `layer` 统计，皆并入 `profiler.snapshot().fastPath`。
> **v1.6.2** 为纯性能版本：Rust 内核仅升版本号（`1.6.2` / `10602`），导出与 API 不变；优化集中在 JS/渲染层（layer 增量平移、小地图节流前置/尺寸缓存/合图总览、drawEnemy 去分配）。
> **v1.6.3** 为性能优化第三轮（针对 APK JNI 跨桥）：Rust 内核新增 `tick_pack`（12 字段含输入位掩码）/ `cam_step_pack`（8 字段）与 `input::action_masks()`，wasm 与 JNI 各 +3 导出（JNI 126→**129**）；JS `PACK_FAST` 在 `jni`（或 `__lvPack=true`）启用，每帧内核调用基地 20→**2.0**、第一幕 21.6→**3.0~4.1**；默认帧率 60（旧档默认不限迁移 60，手选不限保留）；流畅画质跳过整屏后期层。

> **v1.6.5** 为 2D 渲染操作数削减版：通用精灵缓存（1.25×–2× 离屏烘焙 + drawImage）把基地移动 2400→486 ops/帧、第一幕 1800→350 ops/帧（-80%）；标准画质不再整屏合成胶片后期层；小地图节流 0.18s。> **v1.6.4** 为移动端 2D 渲染性能与 DRS 稳定版（不新增导出）：触屏基准像素倍率 `baseDpr` 1.5→**1.0**；`textWidth` 缓存；关闭门体 2× 精灵缓存；基地静态层并入东/南门外门槛/岗亭/栈桥；背景缓存 `alpha:false`；小地图节流 0.12s；Rust `drs.hold_after_drop` 降档后单向锁定，`set_scene` 保留已学系数（不重置 DRS、不重建画布），`scenes.scale()` 仅 gameplay 乘 DRS；单测 131；wasm 205173 B。
> `LVEngine.selftest()` 共 **40** 项（Rust 侧 17 项 + 原生内核 1 项 + 引擎子系统 22 项），`LVEngine.info()` 返回完整快照。

## 3. Rust 内核（`rust/lvengine`）

| 文件 | 职责 | 关键常量 |
| --- | --- | --- |
| `lib.rs` | 版本（`VERSION = "1.7.0"`、`version_code() = 10700`）、模块导出 | — |
| `engine.rs` | 每帧状态机 + 子系统聚合 + 全部 JSON 协议（`overlay_json / info_json / selftest_json` 等）；v1.6.3 `tick_pack`（12 字段，跳过帧 `steps=-1` 且不清输入边沿）/ `cam_step_pack`（8 字段）；**v1.6.4** `set_scene` 不再 `drs.reset()`（保留已学降档系数） | — |
| `time.rs` | 固定步时钟 + 帧率上限截止时刻累加器 | `STEP = 1/60`、`MAX_STEPS 4` |
| `drs.rs` | 动态分辨率状态机；**v1.6.4** `hold_after_drop` 降档后单向锁定（仅 `reset()` 解锁） | `MIN 0.55 / MAX 1.0`、窗口 30 帧 |
| `pacing.rs` | 180 帧环形缓冲遥测 | `N = 180` |
| `profiler.rs` | 分阶段 EMA | `K = 0.08` |
| `scenes.rs` | 场景表 | 11 个场景 |
| `rng.rs` | SplitMix64 | 64 bit 状态 |
| `hash.rs` | CRC32（IEEE） | 标准向量 `123456789 → cbf43926` |
| `query.rs` | 碰撞查询宽相位 + 精确测试 | `MAX_COLLIDERS 4096`、`MAX_CELLS 262144` |
| `nav.rs` | 导航流场 + A* 寻路（v1.5.0） | `MAX_NAV_CELLS 524288`、`NEAREST_R 5`、`FOCUS_NONE -9999`、`PATH_DEFAULT_MAX_EXPAND 120000`、`PATH_MAX_EXPAND_CAP 200000` |
| `camera.rs` | 2D 摄像机 | `FOLLOW_K 6.5`、`TRAUMA_MAX 1.8`、`PUNCH_MAX 1.6`、`SHAKE_PX 15`、`PUNCH_ZOOM 0.027` |
| `input.rs` | 输入映射；v1.6.3 `action_masks() -> (down,pressed,released)` 位掩码 | `MAX_ACTIONS 24`、`MAX_KEYS 32`、`DEFAULT_DZ 0.16`、`DEFAULT_CURVE 1.25`、掩码上限 32 动作 |
| `anim.rs` | 补间动画（v1.5.0） | `MAX_TWEENS 512`、`EASE_COUNT 14`、`LOOP_INF -1`、`MAX_LAP_STEPS 64` |
| `physics.rs` | 运动学圆体碰撞求解（v1.5.0） | `MAX_SUBSTEP_PX 7`、`MAX_SUBSTEPS 4096`、`RESOLVE_PASSES 2` |
| `noise.rs` | 程序化噪声（v1.6.0）：`hash_u32 / value2 / perlin2 / fbm2 / ridged2 / billow2 / worley2` + `Noise` 统计门面 | `MAX_OCTAVES 8` |
| `steer.rs` | 转向与群集（v1.6.0，v1.6.1 性能）：`SteerSystem`（512 智能体池、8 种行为位掩码、邻居查询、AVOID 走 `QueryWorld` 射线）；v1.6.1 全缓冲复用 + 稠密均匀网格宽相位（`gridSteps` 统计） | `MAX_STEER_AGENTS 512`、`ATT_SEEK 1 … ATT_AVOID 128`、`STEER_GRID_MIN 96`、`STEER_GRID_MAX_CELLS 4096`、密度阈值 8% |
| `fsm.rs` | 有限状态机（v1.6.0）：`FsmSystem`（事件/每帧守卫/超时、变量、通配 from、JSON dump/stats） | `MAX_FSM_MACHINES 16`、`STATES 32`、`TRANSITIONS 128`、`VARS 16` |
| `wasm_api.rs` | wasm C ABI（`lv_*` 导出 + `lv_call(op)` JSON 通道；v1.6.0 增 40 个导出：`lv_noise_*` 7 / `lv_steer_*` 16 / `lv_fsm_*` 17；**v1.6.1 增 7 个零 JSON 快路径**：`lv_tick_fast / lv_tick_field / lv_cam_step_fast / lv_cam_field / lv_input_down_idx / lv_input_pressed_idx / lv_input_released_idx`，并复用 OUT 容量；**v1.6.3 增 3 个打包导出**：`lv_tick_pack / lv_cam_step_pack / lv_input_stick_pack`） | wasm 205173 B / 内嵌 b64 273564 字符 |
| `jni_api.rs` | 139 个 `Java_com_lambvespers_game_LVNativeBridge_native*`（v1.6.0 +40，v1.6.1 +7，v1.6.3 +3：`nativeTickPack / nativeCamStepPack / nativeInputStickPack`；**v1.7.0 +10 GL 渲染符号**：`nativeGlCapable / nativeGlSurfaceCreated / nativeGlSurfaceResize / nativeGlSurfaceDestroyed / nativeGlUploadTex / nativeGlFrame / nativeGlReady / nativeGlAvailable / nativeGlGeneration / nativeGlStats`） | — |
| `glrender.rs`（v1.7.0） | **自研 OpenGL ES 2.0 2D 渲染器（APK 专用，`cfg(not(wasm32))`）**：EGL 窗口/离屏 pbuffer 双模式、双 shader、模板缓冲非零环绕填充（复合路径孔洞）、256×1 渐变 LUT（线性/径向）、描边/圆角接头/线帽、纹理 alpha/混合（source-over/lighter/screen）、`C/U` 裁剪栈、4×MSAA 尝试；独立 `lv-gl-render` 线程 + 帧合并队列 + 纹理上传队列；通过 JNI `nativeGl*` 10 个导出及 `NativeGLView`（SurfaceView）+ 透明 WebView 合成；宿主 EGL pbuffer 单测 `gl_smoke_offscreen` / `gl_compound_hole` / `gl_capture_file_render` | `Frame protocol: S/R/F/G/K/T/C/U`；纹理经 `toDataURL(PNG)` → Java Bitmap(ARGB_8888) → RGBA8 |
| `build.rs`（v1.7.0） | Android 链接 `EGL/GLESv2/android/log`，Linux 链接 `EGL/GLESv2`（宿主测试） | — |

## 4. 子系统 API 参考（JS 门面）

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

### 4.4 `LVEngine.anim` —— 补间动画 / 缓动（Rust `anim.rs`）

```js
LVEngine.anim.eases                                // 14 个缓动名：linear, quadIn, quadOut, quadInOut, cubicIn, cubicOut, cubicInOut, quartOut, sineInOut, expoOut, backOut, elasticOut, bounceOut, circOut
LVEngine.anim.easeIndex(nameOrId)                  // 名称 → 0..13；数字透传；未知 → -1
LVEngine.anim.ease(idOrName, t)                    // 缓动求值（t 钳到 [0,1]、NaN→0、越界→1、未知→linear）
LVEngine.anim.start({ from, to, dur, ease, delay, yoyo, loop, loops, group }) // → id(>=1) 或 -1（非法 / 池满 512）
LVEngine.anim.tick(dt)                             // 推进 dt 秒 → 本次完结数（delay 消耗 / 跨多趟连续结算，单帧最多 64 趟）
LVEngine.anim.value(id) / progress(id)             // 当前值 / 趟内进度 0..1（不存在 → null）；delay 期间 value=from、progress=0
LVEngine.anim.done(id)                             // 1 完成 / 0 进行中 / -1 不存在
LVEngine.anim.cancel(id) / cancelGroup(g) / cancelAll() // 取消（cancelGroup(0) 忽略）
LVEngine.anim.active() / dump() / stats()          // 活跃数 / {tweens:[{id,group,value,from,to,t,dur,p,ease,dir,loop,loops,yoyo,done}]} / {active,total,started,finished,cancelled,ticks,capacity:512,eases:14,js}
```

语义要点：
- **yoyo**：去程 `dir=+1`（进度 `t/dur`），回程 `dir=-1`（进度 `1−t/dur`，值 `to+(from−to)·ease(p)`）——往返连续无跳变；`loop: true` 无限，`loop: n` 共 n 趟（yoyo 时 1 趟 = 去 + 回），`loops` 直传内核（0 单次 / n 额外重复 n 次 / −1 无限）；有限往返结束后停在 `from`。
- **回收**：已完结（含取消）的补间在下一次 `start` 时从池中清除，因此旧 id 在下次 `start` 后查 `value → null` / `done → -1`。
- **健壮性**：`dur<=0`、非有限 `from/to/dur/delay` → `start` 返回 −1；`tick(dt<=0 / NaN)` 返回 0；512 池满返回 −1。

### 4.5 `LVEngine.physics` —— 运动学圆体碰撞求解（Rust `physics.rs`）

```js
LVEngine.physics.move(x, y, dx, dy, r, { maxStep, w, h, margin })
// → { ok:1, x, y, hit, pushes, steps, dist } 或 null（参数非法 / 碰撞世界未装载）
LVEngine.physics.overlap(x, y, r)   // → { hit, nx, ny, depth, id, kind }（最深穿透：法线指向外 + 深度 + 碰撞体 id/kind）
LVEngine.physics.stats()            // { calls, steps, pushes, clamps, overlaps, hitMoves, substep:7, substepsMax:4096, passes:2, js:{moves,overlaps} }
```

语义要点：
- **子步防隧穿**：位移长度 `len` 按 `maxStep`（默认 7px，≤1024）拆成 `n = ceil(len/maxStep)` 个子步（≤4096），逐子步移动后做 2 遍顺序推出。
- **与 `core.js resolveEntity` 同式**：矩形推出（圆-矩形最近点，圆心在矩形内时按最近面推出），圆形推出（`d2>1e-4` 沿径向、否则 `(1,0)` 水平方向），注册顺序 = 墙 → 矩形 → 圆（`QueryWorld` 的 id 序）。
- **世界边界钳制**：`w>0 且 h>0` 时钳到 `[r+margin, w−r−margin]`（`w<=0` 或 `h<=0` 不钳制）；钳制也算一次 `hit`。
- **计数**：`calls`（每次有效求解）/ `steps`（子步总数）/ `pushes`（推出次数）/ `clamps`（发生边界钳制的子步数）/ `hitMoves`（有碰撞或钳制的求解次数）/ `overlaps`（穿透探测调用数）。
- **接入**：`combat.js` 闪避（`dashT=0.17s`、820px/s）时若 `!G.interior && !p.onWall && !G.driving && !G.rideBoat` 则调用 `physics.move(p.x, p.y, dashDirX·dLen, dashDirY·dLen, p.r, { maxStep: 7, w: WORLD.w, h: WORLD.h, margin: 2 })`，成功后 `resolveEntity` 再按动态规则（闸门 / 海岸浅滩 / 深水）兜底一次。

### 4.6 `LVEngine.nav.findPath` —— A* 网格寻路（Rust `nav.rs`）

```js
LVEngine.nav.findPath(x0, y0, x1, y1, maxExpand)
// 成功 → { ok:1, len, rawLen, steps, cost, expanded, start:[x,y], goal:[x,y], waypoints:[[x,y],...] }
// 失败 → { ok:0, reason:'bad_args'|'not_ready'|'unsupported'|'start_blocked'|'goal_blocked'|'unreachable'|'max_expand', len:0, rawLen:0, steps:0, expanded, waypoints:[] }
LVEngine.nav.pathStats()            // { paths, lastLen, lastSteps, lastExpanded, js:{calls} }
```

语义要点：
- **网格**：来自 `nav.build({cell,pad,w,h})` 烘焙的可走性网格（8 邻域、禁切角）；起止格先 clamp 到网格内，阻挡时取 5×5 邻域最近自由格（起止皆阻挡分别返回 `start_blocked / goal_blocked`）。
- **A***：二叉堆 + octile 启发 `10·(dx+dy) − 6·min(dx,dy)`；正交代价 10、对角 14；`maxExpand<=0` 用默认 120000（上限 200000），超过返回 `reason:'max_expand'`。
- **拉直**：从精确起点贪心连到 DDA 视线（对角穿越要求两个正交邻格皆自由）最远的格中心，终点格原本自由时末路点用精确 `(x1,y1)`，否则用最近自由格中心；`len` 为拉直后路点数，`rawLen` 为 A* 原始格数（`steps = rawLen − 1`；同格直接 `len=1, steps=0, expanded=0, waypoints=[[x1,y1]]`），`cost` 为 A* 最优代价（同格 0）。
- **接入**：引擎级寻路服务，游戏侧可按需调用（`nav.pathStats()` 计入 `info().nav`）。

### 4.7 `LVEngine.noise` —— 程序化噪声（Rust `noise.rs`）

```js
LVEngine.noise.maxOctaves                     // 8
LVEngine.noise.value2(x, y, seed)             // 值噪声 [0,1)
LVEngine.noise.perlin2(x, y, seed)            // 梯度噪声 [-1,1]（整数格点为 0）
LVEngine.noise.fbm2(x, y, seed, { octaves, lacunarity, gain })      // 分形布朗运动，默认 4 / 2 / 0.5，octaves 上限 8
LVEngine.noise.ridged2(x, y, seed, opts)      // 脊状分形 [0,1]
LVEngine.noise.billow2(x, y, seed, opts)      // 团状分形 [0,1]
LVEngine.noise.worley2(x, y, seed)            // 细胞（Worley F1）距离
LVEngine.noise.stats()                        // { calls, value, perlin, fbm, ridged, billow, worley, maxOctaves, js:{calls} }
```

- 哈希：`hash_u32`（0x9E3779B1 / 0x7FEB352D / 0x85EBCA77 / 0x846CA68B 混淆），每倍频 seed 派生 `seed + i·131`；`lacunarity<=0 → 2`、`gain<=0 → 0.5`、`gain` 上限 1。确定性纯函数：同参数逐位可复现，JS 位运算镜像逐点对拍误差 ≤1e-9。

### 4.8 `LVEngine.steer` —— 转向与群集（Rust `steer.rs`）

```js
LVEngine.steer.ATT                           // { seek:1, flee:2, arrive:4, wander:8, separation:16, alignment:32, cohesion:64, avoid:128 }
LVEngine.steer.capacity                      // 512
LVEngine.steer.add(x, y, vx, vy, maxSpeed, maxForce, group) // → id(>=1)；非法参数（NaN/Inf、maxSpeed<=0、maxForce<0）→ -1
LVEngine.steer.remove(id) / clear() / count()
LVEngine.steer.setTarget(id, tx, ty)         // 设目标点；返回 1/0
LVEngine.steer.setFlags(id, mask)            // 行为位掩码；返回 1/0
LVEngine.steer.setParams(id, { radius, arriveSlow, avoidLook }) // 非法字段忽略保留原值；返回 1/0
LVEngine.steer.seed(s)                       // 播种游走随机源（SplitMix64）
LVEngine.steer.step(dt)                      // 推进全部智能体 → 本次推进数；dt 非法 → -1 且不计步
LVEngine.steer.x(id) / y(id) / vx(id) / vy(id) / agent(id) / all() / stats()
```

- **行为优先级**：`ARRIVE > SEEK > FLEE`（多个目标类行为同时点亮时只取最高者）；`WANDER` 每帧 `angle += (rng·2−1)·2.4·dt`，期望速度 = 朝向·maxSpeed + 圆偏移；`SEPARATION / ALIGNMENT / COHESION` 仅在同 group（且 group ≥ 0）的邻居半径内生效；`AVOID` 沿速度方向做 `QueryWorld` 射线（探测长度 `avoidLook`），命中则沿法线 `(-nx,-ny)` 推开。
- **积分**：每力先 clamp 到 `maxForce`，合力再 clamp；积分后速度 clamp 到 `maxSpeed`；`add` 时游走初角从自身随机源抽取（id 递增不复用）。
- **agent(id) 字段（17 个）**：`id, group, flags, x, y, vx, vy, speed, maxSpeed, maxForce, neighborRadius, arriveSlow, avoidLook, wanderAngle, tx, ty, hasTarget`；`stats()` 给 `agents/capacity/add/removed/steps/movedAgents/lookups/avoidHits/wanders/clears/att/js.steps`。
- **默认参数**：`neighborRadius 120 / arriveSlow 80 / avoidLook 48`。

### 4.9 `LVEngine.fsm` —— 有限状态机（Rust `fsm.rs`）

```js
LVEngine.fsm.create()                        // → 句柄 { id, states, events, vars, addState, addVar, setVar, getVar, addTransition, setState, fire, tick, current, currentIndex, stateTime, stateCount, machine, dump, destroy }；池满 16 台 → null
LVEngine.fsm.OP                              // { NONE:0, GE:1, LE:2, GT:3, LT:4, EQ:5, NE:6 }
LVEngine.fsm.EVENT_ALWAYS / EVENT_TIMEOUT    // 0 / -1
h.addState(name, timeoutOrOpts)              // → 状态索引 0..31；timeout 单位秒（负数 = 无超时）
h.addVar(name, init)                         // → 变量索引 0..15
h.addTransition(from, to, event, { var, op, value }) // from 可为 '*'（通配）；event 为 null → ALWAYS；'@timeout' → TIMEOUT；字符串事件自动映射 id（从 1）
h.setState(name) / fire(event) / tick(dt)    // fire/tick 返回 1 发生转移 / 0 未转移 / -1 非法
h.current() / currentIndex() / stateTime() / stateCount()
h.machine() / dump()                         // 机器 JSON / 全部机器合并 JSON
LVEngine.fsm.destroy(id) / clear() / stats() // 模块级；stats 给 machines/states/transitions/vars/created/destroyed/entered/taken/fires/ticks/capacity/limits/js.created
```

- **转移匹配（登记顺序）**：`fire(event)` 匹配 `from == 当前 && (event 或 from 通配)`；`tick(dt)` 先累加 `time += dt`，再按登记顺序找 `event == ALWAYS(0)` 且守卫成立的转移；未转移且该状态 `timeout > 0` 到期（只触发一次）则走 `event == TIMEOUT(-1)` 的转移；进入新状态时间清零。
- **守卫**：`op` 对变量与阈值做比较（`EQ` 为 `|a−b| < 1e-9`）；`var` 不存在的守卫视为不成立。

### 4.10 `LVEngine.layer` —— 离屏静态图层（v1.6.1 → v1.6.2 增量平移）

```js
LVEngine.layer.available                     // 当前环境可创建离屏画布
LVEngine.layer.drawWorld(g, opts, bake)      // 按主画布当前变换渲染静态层，返回 1=整张烘焙 / 2=命中 / 3=增量平移 / 0=放弃
//   opts = { key, cw, ch, pad（默认 240 设备像素）, maxPx（默认 2560） }
//   bake(ctx, rect{x0,y0,x1,y1}) 在离屏画布上按世界坐标重放静态绘制
LVEngine.layer.invalidate()                  // 清除缓存（下一帧整张重烘）
LVEngine.layer.dispose()                     // 释放离屏画布并从 assets 注销
LVEngine.layer.stats()
// → { available, cached, key, scale, rect:{wx,wy,pw,ph,pad}, bakes, hits, shifts, strips, draws, skips,
//     hitRate, bakeMs, shiftMs, lastBakeMs, lastShiftMs, mb }
```

- **坐标契约**：缓存画布像素与世界的关系固定为 `world*sc = px + (_gx, _gy)`（`_gx/_gy` 为画布空间原点，单位设备像素），屏幕坐标 = `px + (_gx + tx, _gy + ty)`。
- **命中（2）**：key / 尺寸相同、缩放比 `|k−1| ≤ 3%`（拳击后坐力等小幅缩放走最近邻缩放贴，不重烘）、缓存盖住整个视口。
- **增量平移（3，v1.6.2）**：`|k−1| < 1e-6`、同签名同尺寸、`pad ≥ 16` 且视口将出覆盖区时——`ctx.drawImage(cv, -kx, -ky)` 整像素自拷贝旧内容，`_gx += kx; _gy += ky`，再只对露出的 x 条带（整高）与 y 条带（整宽）做 `clip → clearRect → setTransform(sc,0,0,sc,-_gx,-_gy) → bake(世界rect)`；触发边距 `mg = max(4, floor(pad/4))`，位移量 `kx = round(-pad - dx)`（平移后 `dx` 回到 `-pad ± 0.5`）。条带成本 ≈ 条带宽度 / 全宽，整张重烘在被 240px pad 稀释后仍为全幅重放，因此基地奔跑实测 11.7ms → 0.3ms。
- **整张重建（1）**：`wx = floor(-tx/sc − pad/sc)`（世界原点取整，保证设备像素与世界坐标严格对应），清画布 → `setTransform` → `bake` → 记录 `_key/_sc/_gx/_gy/_cw/_ch/_pad`。落点见 `drawWorld` 未命中分支。
- **回退**：`pad < 16`、换 key / 尺寸、缩放比 `> 3%` 或 `|k−1| ≥ 1e-6` 均整张重烘；`dispose()` 后在 `stats()` 中 `cached=false / mb=0 / rect=null`。
- **显存登记**：每次烘焙 `assets.track('layer','cache',cv)`，`info().layer` 与性能浮层 `图层 烘B/移S/中H/耗时ms` 可查。
- **测试**：`tests_v162/test_engine162_layer.py`（合成 500 帧平移逐点验色映射 0 误差、缩放/pad/key/dispose 边界、真实基地奔跑 3s：bakes=0 · shifts≥1 · shiftMs<8ms）。

### 4.11 跨桥打包快通道（v1.6.3，APK JNI 每帧 20+ → 2~4 次）

`PACK_FAST = api.tickPack && api.camStepPack && api.inputStickPack && (nativeKind === 'jni' || window.__lvPack === true)`；`info().fastPath.pack` 可查。浏览器 wasm 默认仍走 v1.6.1 零 JSON 数值快路径，但同一套 `*_pack` 导出已就绪（测试用 `window.__lvPack=true` 强制验证）。

- **`tickPack(now, fpsCap, prevU, prevR, prevP) → "steps,dt,rawDt,rawMs,fps,drs,resized,active,skipped,downMask,pressedMask,releasedMask"`**：`steps=-1` 表示本帧被帧率上限跳过；**跳过帧不读也不清输入边沿**（`end_frame` 只在非跳过帧调用），保证 30/45fps 节流时跨跳过帧的按下/松开边沿仍在下一非跳过帧被收到。
- **`camStepPack(dt, tx, ty) → "x,y,ox,oy,trauma,punch,zoom,steps"`**：替代 `camStepFast + 8×camField`，逐帧一次跨桥。
- **`inputStickPack(x, y, dz, curve) → "x,y,len"`**：替代 `inputStick + stickX/Y/Len` 4 次跨桥（每次 pointermove 同步拖动立即生效，不占用 tick 时隙）。
- **输入位掩码快照**：`input._applyMasks(d, p, r)` 保存本帧掩码（`_snap.valid=true`），`input.down/pressed/released(action)` 直接位测（动作下标 = `inputStats().actions` 登记顺序，先查缓存）；`bind/unbind/clearBindings/keyDown/keyUp/clear/endFrame` 调 `_invalidate()` 使快照失效，事件回调里的直接查询自动回落原生查询并刷新下标表；`input.endFrame()` 在 `PACK_FAST` 下只 `_invalidate()`，不再过桥。
- **实测（模拟打包通道，`tests_v163/test_pack163.py`）**：基地静止/移动每帧 2.0/2.1 次（`lv_tick_pack` 1 + `lv_cam_step_pack` 1，移动时 `lv_nav_flow` 0.1）；第一幕静止/移动 3.0/4.1 次（另 `lv_query_clear` 1~2）；摇杆 `lv_input_stick_pack=1`，`endFrame` 0 次；移动坐标与旧路径一致。

## 5. 双桥对照

| 通道 | Web（wasm） | Android（JNI） | 说明 |
| --- | --- | --- | --- |
| 状态/JSON | `lv_call(op 18/19/20)` + `lv_out_*` | `nativeNavStats / nativeCamStats / nativeInputStats` | 字符串取回经 OUT 缓冲 |
| nav | `lv_nav_build / flow / dir / dir_x / dir_y / blocked_at / dist_at / focus_x / focus_y / dump_grid / dump_flow / stats` | `nativeNavBuild / NavFlow / NavDir / NavDirX / NavDirY / NavBlockedAt / NavDistAt / NavStats / NavFocusX / NavFocusY` | `dir` 方向打包成 i32（高 16 位 x、低 16 位 y，各 `round(v·32767)` 补码；精度 ±1/32767 ≈ 3e-5） |
| camera | `lv_cam_configure / snap / reset / shake / punch / step / stats / zoom` | `nativeCamConfigure / CamSnap / CamReset / CamShake / CamPunch / CamStep / CamStats / CamZoom` | `step` 返回 JSON |
| input | `lv_input_bind(len_a, len_c, append) / unbind / key_down / key_up / clear / end_frame / down / pressed / released / clear_bindings / stats / stick / stick_x / stick_y / stick_len` | `nativeInputBind(String,String,int) / …` | wasm 侧字符串经 `INBUF`（`lv_in_ptr`）传入 |
| anim（v1.5.0） | `lv_anim_ease / start / tick / value / progress / done / cancel / cancel_group / cancel_all / active / dump(OUT) / stats(OUT or op 21)` | `nativeAnimEase / AnimStart / AnimTick / AnimValue / AnimProgress / AnimDone / AnimCancel / AnimCancelGroup / AnimCancelAll / AnimActive / AnimDump / AnimStats` | `start(from,to,dur,ease,delay,yoyo:i32,loops,group)→id`；`dump/stats` 返回 JSON 字符串 |
| physics（v1.5.0） | `lv_phys_move(x,y,r,dx,dy,maxStep,w,h,margin)→i32` + OUT JSON；`lv_phys_overlap(x,y,r)→i32` + OUT JSON；`lv_phys_stats`/op 22 | `nativePhysMove(9 d)→String / nativePhysOverlap(3 d)→String / nativePhysStats→String` | `move` 返回 1=有效（OUT 里 `ok:1`）/ 0=无效 |
| path（v1.5.0） | `lv_nav_find_path(x0,y0,x1,y1,max_expand)→i32` + OUT JSON；`lv_nav_path_stats`/op 23 | `nativeNavFindPath(4 d + jint)→String / nativeNavPathStats→String` | 返回 1=找到路径 / 0=失败（OUT JSON 带 `reason`） |
| noise（v1.6.0） | `lv_noise_value / perlin / fbm / ridged / billow / worley`（3 参，fbm 类带 `(x,y,seed,octaves,lac,gain)`）+ `lv_noise_stats(OUT)` | `nativeNoiseValue / Perlin / Fbm / Ridged / Billow / Worley / NoiseStats→String` | 返回噪声值（f64）或 JSON |
| steer（v1.6.0） | `lv_steer_add / remove / clear / count / set_target / set_flags / set_params / seed / step / x / y / vx / vy / agent(OUT) / dump(OUT) / stats(OUT)` | `nativeSteerAdd … nativeSteerStats`（16 个） | `step` 返回推进数，非法 dt 返回 -1 |
| fsm（v1.6.0） | `lv_fsm_create / destroy / clear / add_state / add_transition / add_var / set_var / get_var / set_state / fire / tick / current / state_time / state_count / machine(OUT) / dump(OUT) / stats(OUT)` | `nativeFsmCreate … nativeFsmStats`（17 个） | 字符串参数经 `INBUF` 传入 |
| 打包快通道（v1.6.3） | `lv_tick_pack / lv_cam_step_pack / lv_input_stick_pack` | `nativeTickPack / nativeCamStepPack / nativeInputStickPack`（3 个） | 单次跨桥返回逗号分隔字符串；`tickPack` 12 字段含 down/pressed/released 位掩码 |
| 快路径（v1.6.1） | `lv_tick_fast(now,cap,u,r,p)→i32`（bit30 成功 · bit0 resized · bit1 skipped · bit2 active · bits4..19 steps）+ `lv_tick_field(i)`（dt/rawDt/rawMs/fps/drs）；`lv_cam_step_fast(dt,tx,ty)→i32` + `lv_cam_field(i)`（x/y/ox/oy/trauma/punch/zoom/steps，对应 Rust `cam_step_raw`）；`lv_input_down_idx / lv_input_pressed_idx / lv_input_released_idx(idx)` | 同名 JNI：`nativeTickFast(…,double[5]) / nativeTickField / nativeCamStepFast(…,double[8]) / nativeCamField / nativeInputDownIdx / nativeInputPressedIdx / nativeInputReleasedIdx`（7 个） | 热路径免 JSON 解析/拼接；数值写入复用静态数组，字段按下标读取 |

## 6. 构建与测试（完整链路）

```bash
export PATH="$HOME/.cargo/bin:$PATH"
cd rust/lvengine && cargo test --release            # Rust 单测 131 项
cd ../.. && bash rust/build_wasm.sh                  # → rust/lvengine.wasm (205173 B)
ANDROID_HOME=/path/to/android-sdk bash rust/build_android.sh   # → jniLibs/<abi>/liblvengine.so
python3 build.py                                     # → index.html（内嵌 wasm b64 273564 字符）
ANDROID_HOME=... VERSION_NAME=1.7.0 VERSION_CODE=24 bash android/tools/build_apk.sh
```

测试资产（Playwright 真实页面）：
- `tests_v166/test_perf164.py` / `test_engine163*.py` / `test_pack163.py` / `smoke_v163.py` / `visual_diff_v163.py` —— **v1.6.6 全套**（沿用 v1.6.5 套件并适配版本）：冒烟 40/40 · perf 19/19 · 打包 20/20 · 引擎/图层/子系统/内核回归全过 · 视觉等价（门体/静态层/画质对比通过；打包 vs 默认第一幕为 headless 帧调度偶发项）· 无 JS 报错；opfn 操作数实测 v1.6.5→v1.6.6：base_move 448→**290 ops/帧**、ch1_idle 355→**217 ops/帧**。
- `tests_v164/test_perf164.py` —— **v1.6.4 专项（19 项）**：触屏 `baseDpr=1.0`（mid 画布宽 844 / 高清 1.3×=1097 / 流畅 0.62×=523 · 桌面仍 2.0×）；基地静态层门槛/岗亭只随烘焙调用；关闭门体精灵烘焙后矢量调用不随帧增长、开门动画仍走矢量；`textWidth` 二次命中 0 次真实 `measureText`；DRS 慢帧降档 → 快帧单向锁定不升档 → 暂停/恢复保留系数与画布 → 切回基地保留系数不重建 → 显式 `drs.reset()` 回 1.0 且画布恢复 844。
- `tests_v164/test_engine163.py` / `test_engine163_regress_engine.py` / `test_engine163_regress_subsystems.py` / `test_engine163_layer.py` / `smoke_v163.py` / `visual_diff_v163.py` —— v1.6.4 全套（沿用 v1.6.3 套件并适配新语义：离开章节保留 DRS 系数、显式 reset 复位）：专项、内核回归、子系统回归、图层回归、冒烟 40/40 与视觉等价（东门外静态层 vs 矢量 mean_abs 0.207 · 港区 0.0 · 门精灵 vs 矢量 0.037 · 打包 vs 默认 <0.19 · 流畅画质 12.75）。
- `tests_v163/test_pack163.py` —— **v1.6.3 专项（20 项）**：默认/强制打包开关；`info().fastPath.pack`；selftest 40 项；`stick` 单次 `lv_input_stick_pack` 且输出 {0.8,0.6,1.0}；`endFrame` 0 调用；基地静止/移动 2.0/2.1 次、第一幕 3.0/4.1 次；无逐动作 down/pressed/released；移动坐标与旧快路径一致；30fps 限帧下跨跳过帧按下/松开边沿不丢；默认 60 与旧档 `fps=0` 迁移/手选不限保留/显式 30/45 保留。
- `tests_v163/test_engine163.py` / `test_engine163_regress_engine.py` / `test_engine163_regress_subsystems.py` / `test_engine163_layer.py` / `smoke_v163.py` / `visual_diff_v163.py` —— v1.6.3 版本的专项、内核回归、子系统回归、图层回归、冒烟与跨版本/打包通道视觉等价（v1.6.2 vs v1.6.3 与 默认 vs 打包：动态实体以外的世界/玩家/后期逐像素等价 mean_abs≤0.92/255、>24 差像素 ≤0.44%；流畅画质按预期跳过后期层 mean_abs 12.9）。
- `tests_v162/test_engine162_layer.py` —— **v1.6.2 专项**：layer 合成场景 500 帧增量平移（返回码 1/2/3 计数、地图映射逐点验色与整张重烘内部色块 0 差异、dx 回位/覆盖/缩放 1.005 缩放贴 vs 1.05 重烘/pad=8 不启用/换 key/dispose）；真实基地奔跑 3s（bakes=0 · shifts=3 · strips=3 · shiftMs 0.3ms）；小地图节流前置（85ms 内 20 次调用 0 次 drawImage）、尺寸缓存与 ResizeObserver、`miniHubBase` 1024×757 概览缓存复用与 key；drawEnemy 常量与浮层文案。
- `tests_v162/test_engine162.py` / `test_engine162_regress_engine.py` / `test_engine162_regress_subsystems.py` / `smoke_v162.py` / `visual_diff_v162.py` / `bench_v162.py` —— v1.6.2 版本的专项、内核回归、子系统回归、冒烟、视觉等价与基准。
- `tests_v161/test_engine161.py` —— 专项：启动 / 版本 1.6.1 / 19 模块 / 自检 40 项（含「离屏图层（引擎）」）/ v1.6.1 快路径（`layer.available` · `camera.fast` · `input.fast` · `layer.stats`）；noise / steer / fsm 全套行为与对拍；基地 14080×10240 与第一幕 60fps、浮层含 `图层 烘B/中H`。
- `tests_v161/test_engine161_regress_engine.py` / `test_engine161_regress_subsystems.py` —— 内核回归（无 JS 回退 / 帧率上限 / DRS / 浮层 / 门禁）与子系统回归（cull/spatial/assets/rng + 19 模块表 + 自检 40 项，29 项全过）。
- `tests_v161/smoke_v161.py` —— 冒烟：版本 / 内核 / 快路径全开 / 基地 idle 与移动烘焙命中（hitRate≈98.9%）/ 自检 40/40 / 第一幕 60fps。
- `tests_v161/visual_diff_v161.py` —— 图层路径 vs 直绘路径 `bgCanvas.toDataURL()` 逐像素对比（4 场景 total_px 7,996,800 · diff_px=0）。
- `tests_v161/render_bench_v161.py` / `micro_v161.py` —— 页内紧循环 render 基准（基地 1.96 vs 3.16 ms/帧，-37.9%）与引擎微基准（camera.step 2.7→0.5µs、input.down 1.3→0.15µs、稀疏 512 群集 step 232→200µs）。
- `tests_v160/test_engine160.py` —— 专项 36 项：启动 / 版本 1.6.0 / 18 模块 / 自检 39 项；noise（240 随机点 × 6 函数与 JS 位运算镜像逐点对拍 ≤1e-9、值域/格点/默认/统计）；steer（参数校验/512 容量/六种行为/力与速度限幅/游走同种子确定性/合成墙 AVOID 射线/非法 dt 返回 -1 且不计步/JSON 形状/stats 同步）；fsm（命名外观/事件与守卫优先级/每帧守卫/超时只触发一次/通配 from/非法项/容量 16/销毁与统计）；基地 14080×10240 与第一幕 60fps 回归、三池无残留。
- `tests_v160/test_engine160_regress_engine.py` / `test_engine160_regress_subsystems.py` —— 引擎回归与子系统回归（含 noise/steer/fsm）。
- （历史）`tests_v150/test_engine150.py` —— 专项 33 项：启动 / 版本 1.5.0 / 15 模块 / 自检 33 项；anim（14 种缓动 × 13 采样点 = 182 点对拍最大误差 2.2e-16、生命周期 / delay / yoyo+loop / 取消与分组 / 池 512 / overshoot / dump+stats / 非法参数）；physics（合成世界 12 点 overlap + 70 例 move 与 JS 同式参照对拍 0 差异、薄墙不隧穿、边界钳制、w=h=0 不钳、非法 null、stats）；nav.findPath（合成世界主例 + 20 随机 + 阻挡目标 + 同格 + bad_args / max_expand / unreachable + 禁切角 + 第一幕 10 对 + 基地 8 对随机寻路 A* 代价与 JS Dijkstra 最优代价 0 差异、路点 DDA LOS 全合法）；闪避接入（空地 150.3px / calls+11 / 贴墙停 33=48−15 / hitMoves+10 / 贴边钳 17=r+2）；第一幕与基地 60fps、自检 33 项全过、浮层含 `补间 0 · 物理 N`、snapshot 含 anim/physics。
- `tests_v150/test_engine150_regress_engine.py` —— 内核只由 Rust 执行、无 JS 引擎实现、帧率上限、DRS、浮层（含 `补间 / 物理`）、无内核环境门禁。
- `tests_v150/test_engine150_regress_subsystems.py` —— cull / spatial / assets / rng / storage 回归 + info().anim / physics 字段。

## 7. 性能基线（headless Chromium / SwiftShader，1440×900）

| 场景 | 帧率 | 说明 |
| --- | --- | --- |
| 大厅序幕 | 58–60 fps | 静态世界一次烘焙 + 整数像素直贴 |
| 第一幕（128×62 导航网格） | ~60 fps | `updateFlow` 一次 wasm 调用，CPU 耗时 < 0.1 ms |
| 基地合图（440×320 网格，有界 56 格流场） | 59–60 fps | 访问格 ~2.8k / 次；渲染裁剪 338/360 |
| v1.6.1 基地 render（页内紧循环） | layer on 1.96 vs off 3.16 ms/帧 | -37.9%，图层烘焙命中 98%+ |
| v1.6.1 第一幕 ×8 节流 | 19.9 → 21.7 fps；total 8.59 → 6.30 ms | -27% total |
| v1.6.2 基地奔跑 3s（layer） | 整张烘焙 2 次 11.7ms → **0 次**；平移 3 次 0.3ms | 平移条带成本 -97% |
| v1.6.2 `hub_minimap_ms`（紧循环中位） | 0.338 → 0.045 ms/帧 | -86.7% |
| v1.6.2 `base_hud` / `ch1_hud`（紧循环中位） | 0.058 → 0.009 / 0.014 → 0.010 ms/帧 | -84.3% / -28.6% |
| v1.6.2 函数耗时（无节流 base_move） | updateHUD 0.255→0.044 · drawMiniMap 0.236→0.032 ms/次 | -83% / -86% |
| v1.6.3 每帧内核调用（模拟打包通道） | 基地 20 → **2.0** 次；第一幕 21.6 → **3.0~4.1** 次 | 跨桥次数 -90% / -83%（APK JNI 收益） |
| v1.6.3 摇杆 pointermove 跨桥 | 4 次 → **1 次**（`inputStickPack`） | -75% |
| v1.6.4 触屏画布（844×390 · mid） | 1266×585 → **844×390** | 像素 -56% |
| v1.6.4 CPU×8 基地 idle→move | 33.0 → **54.6 fps** | +65% |
| v1.6.4 CPU×8 第一幕 idle / move | 29.0 / 42.5 → **54.8 / 59.5 fps** | +89% / +40% |
| v1.6.4 DRS 降档后 | 单向锁定不再升降振荡；暂停/切场景保留系数（0 重建） | 消除周期卡顿 |
| v1.6.5 每帧 canvas 操作数 | 基地移动 2400 → **486**；第一幕 1800 → **350** | **-80%** |
| v1.6.5 精灵缓存 | 基地 38 张烘焙 → 2082 次命中（测试场景） | drawImage 替代复杂矢量 |
| v1.6.5 CPU×8 基地移动 / 第一幕 idle / move | **55.2 / 59.0 / 59.2 fps** | headless CPU×8 · 844×390 触屏 |
| v1.6.6 per-frame canvas 操作数（opfn） | base_move 448 → **290**；ch1_idle 355 → **217** | **-35% / -39%** |
| v1.6.6 `drawMiniMapHub` 单次操作数 | 229 → **110**（4.17Hz 节流） | -52% |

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
| 1.4.0 | 导航流场 / 2D 摄像机 / 输入映射三子系统；JNI 62 导出；wasm 35 新导出；自检 27 项；单测 78 |
| 1.5.0 | 补间动画 / 运动学碰撞求解 / A* 网格寻路三子系统；JNI 79 导出（+17）；wasm +17 导出（op 21/22/23）；自检 33 项；单测 102；闪避位移改由引擎物理求解 |
| 1.6.0 | 程序化噪声 / 转向群集 / 有限状态机三子系统；JNI 119 导出（+40）；wasm +40 导出；自检 39 项；单测 126；wasm 197589 B；`steer.step` 非法 dt 返回 -1 |
| 1.6.1 | 性能优化版：steer 0 分配 + 稠密网格宽相位；双桥 7 个零 JSON 快路径；离屏图层 `LVEngine.layer` + 基地静态层；自检 40 项；单测 128；JNI 126；wasm 203420 B |
| 1.6.2 | 性能优化第二轮：layer 增量平移（自拷贝平移 + 条带重烘，基地奔跑 11.7ms→0.3ms）；小地图节流前置 + 尺寸缓存/ResizeObserver + 合图总览 1024×757 烘焙（`drawMiniMapHub` -83%）；drawEnemy 去分配；内核版本 1.6.2/10602，导出不变；`tests_v162` 全套通过 |
| **1.6.3** | **性能优化第三轮（APK 跨桥）：`tick_pack` / `cam_step_pack` / `input_stick_pack` + 32 位输入位掩码快照（基地每帧内核调用 20→2.0、第一幕 21.6→3.0~4.1）；JNI +3 → 129 导出（Java 桥 133 方法）；wasm 205162 B；默认帧率 60 + 旧档迁移；流畅画质跳过整屏后期层；单测 130；`tests_v163` 全套通过** |
| **1.6.6** | **性能优化第六轮（渲染/合成）：火舌/微粒/NPC 名牌/吊挂物/室内门/改装台箭头精灵化；小地图静态地名烘焙 + 扫描线贴图 + 多类标记合批 + 0.24s 节流；触屏全组件禁用 backdrop-filter + `.fx` 隐藏；opfn base_move 448→290、ch1_idle 355→217 ops/帧；wasm 205173 B；单测 131；JNI 129；`tests_v166` 冒烟/perf/打包/引擎回归全过** |

## 9. 商用与兼容说明

- **许可**：LVEngine 为《血羔晚祷 · LAMB VESPERS》项目自研引擎，源码随本仓库分发；Rust 内核仅依赖 `std`（Android 侧额外依赖 `jni` crate，Apache-2.0/MIT）。
- **确定性**：Rust 端全部计算不使用浮点平台差异敏感路径以外的外部状态；`rng` 固定种子序列可复现；`camera` 的随机偏移由引擎 `rng` 驱动；`noise` 为纯函数、`steer.seed` 固定种子下整段轨迹逐位可复现。
- **离屏图层**：`LVEngine.layer` 画布尺寸 = 视口 + 2×pad（设备像素），上限 `maxPx` 2560；`pad≥16` 才启用增量平移；画布通过 `assets` 登记显存。
- **内存上限**：`query` 4096 碰撞体 / 262144 格；`nav` 524288 格（单格 32px 对应世界 ≤ 约 23000×23000）、A* 展开 ≤ 200000 格；`input` 24 动作 × 32 键；`anim` Tween 池 512；`physics` 单次最多 4096 子步；`noise` 最高 8 倍频；`steer` 512 智能体；`fsm` 16 台 × 32 状态 / 128 转移 / 16 变量。
- **安全**：JS 侧无 `eval`；wasm/JNI 入力字符串走长度前缀的 UTF-8 缓冲；所有外部 JSON 输出由内核序列化（字符串做转义）。
- **平台**：Android 7.0+（arm64-v8a / armeabi-v7a）；Web 端需支持 WebAssembly 的现代浏览器或 Android WebView（Chrome 57+）。
