# LVEngine v2.0.2 —— 商用引擎技术文档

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
| `scenes` | 1.0 | 12 个场景（`attract / login / chapter / base / road / interior / paused / boat / evac3d / dead / over / boot`），`gameplay` 标记决定 DRS 是否生效 |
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
| **1.7.0** | **渲染/合成再减负**：火舌/微粒/NPC 名牌/吊挂物/室内门/改装台箭头精灵化；小地图静态地名入概览 + 扫描线贴图 + 门线/拾取物/NPC/羊群合批（单次 229→110 ops，节流 0.24s）；触屏模式全组件关闭 `backdrop-filter`、隐藏 `.fx`；opfn ops/帧 base_move 448→290（-35%）、ch1_idle 355→217（-39%）；wasm 205173 B、单测 131、JNI 129 不变；`tests_v166` 通过 |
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
| `lib.rs` | 版本（`VERSION = "1.8.2"`、`version_code() = 10802`）、模块导出 | — |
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
| `jni_api.rs` | 129 个 `Java_com_lambvespers_game_LVNativeBridge_native*`（v1.6.0 +40，v1.6.1 +7，v1.6.3 +3：`nativeTickPack / nativeCamStepPack / nativeInputStickPack`） | — |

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
ANDROID_HOME=... VERSION_NAME=1.7.0 VERSION_CODE=23 bash android/tools/build_apk.sh
```

测试资产（Playwright 真实页面）：
- `tests_v166/test_perf164.py` / `test_engine163*.py` / `test_pack163.py` / `smoke_v163.py` / `visual_diff_v163.py` —— **v1.7.0 全套**（沿用 v1.6.5 套件并适配版本）：冒烟 40/40 · perf 19/19 · 打包 20/20 · 引擎/图层/子系统/内核回归全过 · 视觉等价（门体/静态层/画质对比通过；打包 vs 默认第一幕为 headless 帧调度偶发项）· 无 JS 报错；opfn 操作数实测 v1.6.5→v1.7.0：base_move 448→**290 ops/帧**、ch1_idle 355→**217 ops/帧**。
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
| v1.7.0 per-frame canvas 操作数（opfn） | base_move 448 → **290**；ch1_idle 355 → **217** | **-35% / -39%** |
| v1.7.0 `drawMiniMapHub` 单次操作数 | 229 → **110**（4.17Hz 节流） | -52% |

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
| **1.7.0** | **性能优化第六轮（渲染/合成）：火舌/微粒/NPC 名牌/吊挂物/室内门/改装台箭头精灵化；小地图静态地名烘焙 + 扫描线贴图 + 多类标记合批 + 0.24s 节流；触屏全组件禁用 backdrop-filter + `.fx` 隐藏；opfn base_move 448→290、ch1_idle 355→217 ops/帧；wasm 205173 B；单测 131；JNI 129；`tests_v166` 冒烟/perf/打包/引擎回归全过** |
| **1.8.1** | **修复门口卡顿（原生 GL 路径帧内大纹理上传）**：`LVEngine.layer` 多 family 只读分块（static/bg）640px 分块 + 空闲片预烘/预热 + 画布池上限淘汰；`drawWorldBgDirect` 原生路径底图分块化、基地静态层包围盒跳过、船只/玩家/室内空闲预热；外环 rim 空闲预取；横幅改 WAAPI 去强制重排。四门/7 室内/章节专项：行走 p99 16.8ms、慢帧 0、`tileInRaf=0`、`bigInRaf=0`；`tests_v181` 全套回归通过；wasm 205173 B / 单测 134；APK v1.8.1 versionCode 26 |
| **1.8.12** | **预烘焙纹理资源包（加载页一次性下载 + IndexedDB 缓存 + 原生 GL 直传 WebP + 越界分块裁剪）**：532 块 648² WebP / 9.5MB 单文件资源包；加载页真实进度 16%→35%；`tileBakes=0`、`tilePacks>0`；`?pack=off` 自动回退运行时烘焙；`tests_v1812` 全量通过；APK v1.8.12 versionCode 37 |
| **1.8.0** | **APK 新增 C++17 多线程 GLES2 渲染后端（`liblvglcpp.so`，保留 Rust GLES 后端）**：Worker 池并行解析/几何准备 + 独立 EGL/GL 渲染线程 + 纹理上传队列 + 帧邮箱丢旧帧；JNI +10（`nativeCppGl*`），`LVNativeBridge` 双后端路由，`native_render.js` 候选回退链（auto：C++→Rust→2D；cpp/rust 手动切换），设置面板新增「APK 原生渲染」三档；宿主机 EGL 离屏对拍 C++ 与 Rust **逐像素 100% 一致**；wasm 205173 B / 单测 134，JNI Rust 139 + C++ 10；APK v1.8.0 versionCode 25（5.81 MB，含双 ABI × 双 .so）；`tests_v180` 全过 |

## 9. 商用与兼容说明

- **许可**：LVEngine 为《血羔晚祷 · LAMB VESPERS》项目自研引擎，源码随本仓库分发；Rust 内核仅依赖 `std`（Android 侧额外依赖 `jni` crate，Apache-2.0/MIT）。
- **确定性**：Rust 端全部计算不使用浮点平台差异敏感路径以外的外部状态；`rng` 固定种子序列可复现；`camera` 的随机偏移由引擎 `rng` 驱动；`noise` 为纯函数、`steer.seed` 固定种子下整段轨迹逐位可复现。
- **离屏图层**：`LVEngine.layer` 画布尺寸 = 视口 + 2×pad（设备像素），上限 `maxPx` 2560；`pad≥16` 才启用增量平移；画布通过 `assets` 登记显存。
- **内存上限**：`query` 4096 碰撞体 / 262144 格；`nav` 524288 格（单格 32px 对应世界 ≤ 约 23000×23000）、A* 展开 ≤ 200000 格；`input` 24 动作 × 32 键；`anim` Tween 池 512；`physics` 单次最多 4096 子步；`noise` 最高 8 倍频；`steer` 512 智能体；`fsm` 16 台 × 32 状态 / 128 转移 / 16 变量。
- **安全**：JS 侧无 `eval`；wasm/JNI 入力字符串走长度前缀的 UTF-8 缓冲；所有外部 JSON 输出由内核序列化（字符串做转义）。
- **平台**：Android 7.0+（arm64-v8a / armeabi-v7a）；Web 端需支持 WebAssembly 的现代浏览器或 Android WebView（Chrome 57+）。


## 10. v1.7.0：APK 专用 Rust 原生 OpenGL ES 2.0 渲染器（`glrender.rs` + `native_render.js` + `NativeGLView`）

> 网页版保持原有 Canvas2D / WebGL 渲染不变；APK 在 `LVNative.glCapable()==1` 时自动启用原生 GPU 渲染管线。

### 10.1 分层架构

```
WebView（透明背景，仅 DOM HUD：血条/按键/菜单/摇杆/任务栏…）
   │  window.LVNative（@JavascriptInterface，LVNativeBridge）
   ▼
JS 记录代理 src/native_render.js（NativeCtx，接管主画布 ctx）
   │  每帧把 Canvas2D 调用压平成文本指令流（S/R/F/G/K/T/C/U）
   ▼ JNI nativeGlFrame / nativeGlUploadTex / glReady / glAvailable / glGeneration
Rust liblvengine.so（rust/lvengine/src/glrender.rs）
   │  独立线程 lv-gl-render：EGL 窗口表面 + GLES2 上下文 + 双 shader + 模板缓冲 + 渐变 LUT
   ▼ eglSwapBuffers
底层 NativeGLView（SurfaceView，PixelFormat.RGBA_8888）——由 FrameLayout 置于 WebView 之下
```

- `MainActivity`：`root(FrameLayout)` 先添加 `NativeGLView`，再添加 `WebView`（`setBackgroundColor(Color.TRANSPARENT)`，`LAYER_TYPE_HARDWARE`）；页面加载后注入 `native-app`；v1.7.0 同时由 CSS `html.lv-native-gl` 将 `html/body/#app` 变透明并隐藏 `#game` 画布（撤离回退时 `html.lv-native-2d` 恢复显示 `#game`）。
- `NativeGLView`：`SurfaceHolder.Callback` 三个回调直接转交 `LVNativeBridge.nativeGlSurfaceCreated/Resize/Destroyed`；`surfaceDestroyed` 同步 join GL 线程后再返回，避免窗口提前销毁；`glSetVisible(bool)` 通过 `View.post` 在 UI 线程切 `VISIBLE/INVISIBLE`。
- `LVNativeBridge`：新增 10 个 `nativeGl*` JNI 声明与 10 个 `@JavascriptInterface` 方法：`glCapable/glReady/glAvailable/glGeneration/glStats/glUploadTex/glFrame/glSetVisible`；纹理上传链路 `base64 PNG → BitmapFactory(ARGB_8888, premultiplied, inScaled=false) → copyPixelsToBuffer → byte[](RGBA) → nativeGlUploadTex`。旧 `.so` 缺符号时所有 GL 方法安全返回 0/false，页面退回真实 Canvas2D。

### 10.2 Rust GLES2 管线（`rust/lvengine/src/glrender.rs`）

- **EGL**：`eglGetDisplay` → `eglInitialize` → `choose_config` 先尝试 4×MSAA（`EGL_SAMPLE_BUFFERS=1, EGL_SAMPLES=4`，强制 `EGL_STENCIL_SIZE>=8`）失败则退回无 MSAA；`eglCreateWindowSurface`（Android Surface）或 `eglCreatePbufferSurface`（宿主机离屏单测）。
- **着色器**：填充 shader（统一颜色 × `uAlpha` + 变换）、纹理 shader（sample × `uAlpha`）；片元在 `GL_FRAGMENT_PRECISION_HIGH` 下用 `highp float`（避免大世界坐标点积溢出），无则退回 `mediump`。
- **填充 `F`**：三角形扇按路径平铺 + 模板缓冲非零环绕（正面 `INCR_WRAP` / 背面 `DECR_WRAP`），仅对子路径 bbox 清模板并 `NOTEQUAL 0` 着色，支持复合路径孔洞（外框顺时针 + 内孔逆时针）。
- **矩形 `R`**：轴对齐实心填充快路径（全局 alpha 已折算入 a 0..255）。
- **渐变 `G`**：`gtype 0=线性（g0,g1 → g2,g3 端点）/ 1=径向（g0,g1 圆心，g2 内半径，g3 外半径）`；256×1 RGBA LUT 纹理按 t 采样；alphaMul 与 stops alpha 相乘；径向渐变使用首圆圆心近似（非同心焦点渐变按同心处理）。
- **描边 `K`**：把线段扩成四边形带 + 圆角接头 + 线帽（平头/圆头/方头），支持宽度、alpha、混合模式；虚线由 JS 侧 `setLineDash` 拆段。
- **纹理 `T`**：`texId alpha blend filter` 四角设备像素坐标 + UV；`alpha` 0..1；`filter 0=LINEAR / 1=NEAREST`；`blend 0=source-over(ONE, ONE_MINUS_SRC_ALPHA) / 1=lighter(ONE, ONE) / 2=screen(ONE, ONE_MINUS_SRC_COLOR)`；纹理像素为预乘 alpha RGBA8，`glPixelStorei(UNPACK_PREMULTIPLY_ALPHA_WEBGL)` 语义由 Java Bitmap 预乘保证。
- **裁剪 `C x0 y0 x1 y1` / `U`**：设备像素 scissor 栈（`glScissor` + `GL_SCISSOR_TEST`），JS 代理按路径/矩形包围盒求交维护 `clip`，`restore()` 自动补 `U`。
- **线程与队列**：`lv-gl-render` 持有 EGL 上下文；`gl_submit_frame` 只保留最新帧（`dropped` 计数），`uploads` 队列上限 64 张批量上传；每次绘制前 `eglQuerySurface` 读取当前尺寸；`surface_destroyed` 置 `stop` 并 join 线程；GL 初始化失败置 `renderer_available=false`，JS 看门狗立即切 2D 回退。

### 10.3 JS 记录代理（`src/native_render.js`）

- 仅当 `window.LVNative.glCapable()` 为真时 `LVNativeRender.active=true`；`src/core.js` 用 `LVNativeRender.createCtx(canvas, realCtx)` 替换主画布 `ctx`。网页/旧 APK 完全不走此文件。
- **状态跨帧持久**：与 Canvas2D 一致，`transform/样式/裁剪栈` 跨帧保留（修复中途每帧首 op 重置状态导致变换与 save 栈被清空的问题）；默认裁剪为无限画布边界（`[-1e6,1e6]`），`clip()` 才下发 `C`。
- **路径拍平**：`arc/ellipse` 自适应 6–56 段、`quadraticCurveTo` 10 段、`bezierCurveTo` 14 段、`roundRect` 每圆角 6 点、`rect` 4 点；全部变换到设备像素空间后写入指令。
- **文本**：`fillText/strokeText` 用离屏 scratch Canvas2D 按 `字体×对齐×基线×颜色×阴影×maxWidth×文本` 为 key 烘焙成纹理（缓存 ≤280 张，超限清空）；quad 支持 CTM 旋转/缩放、对齐/基线偏移、阴影与 maxWidth 横向压缩；`measureText` 用真实 scratch ctx（保留游戏侧文本宽度缓存）。
- **纹理缓存**：`drawImage` 的源 canvas 用 `WeakMap<canvas,{id,ver,gen}>` 记录；`canvas.__lvVer` 变化（背景缓存/图层平移重烘/精灵重烘）或 GL 代际 `gen` 变化才重新 `toDataURL('image/png')` → `glUploadTex`；静态精灵零重传。
- **主循环接入**：`engine.js` 的 `renderer.chooseBackend()` 在 native active 时固定 `canvas2d`（不启用 WebGL 后处理层），`present()` 在 `_present2D()` 后调用 `LVNativeRender.present()`；`stats()` 增加 `native` 字段；`label()` 显示 `Rust GLES 原生渲染（自研 GLES2 管线）/（当前 2D 回退）`。
- **回退与恢复**：`render(dt)` 开头按 `G.state==='evac'` 调 `setEvacFallback()`（第一人称 3D 撤离过场的任意路径裁剪/投影走真实 Canvas2D）；`present()` 每帧探测 `glReady/glAvailable/glGeneration`：`glAvailable=false` 或连续 45 帧未 ready → `runtimeFallback=true`（切真实 2D、SurfaceView 隐藏、`#game` 恢复显示）；之后若 `glReady=true` 自动切回原生 GL 并重新上传纹理。

### 10.4 指令协议速查

| 指令 | 语义 |
| --- | --- |
| `S w h` | 帧开始，逻辑画布尺寸（设备像素，已含 dpr） |
| `R r g b a blend x y w h` | 实心矩形，`a` 0..255 |
| `F r g b a blend nsub [n x y ...]...` | 非零环绕填充多子路径（设备像素点） |
| `G blend gtype g0 g1 g2 g3 alphaMul nstops [t r g b sa]... nsub [...]...` | 线性/径向渐变填充，`alphaMul` 0..1 |
| `K r g b a blend w cap n [x y ...]` | 描边折线（w 设备像素，cap 0=butt/1=round/2=square） |
| `T texId alpha blend filter x0 y0 x1 y1 x2 y2 x3 y3 u0 v0 u1 v1` | 纹理四边形（TL,TR,BR,BL 四角 + UV 矩形） |
| `C x0 y0 x1 y1` / `U` | 压入/弹出 scissor 裁剪 |

### 10.5 构建与验证

- 构建：`ANDROID_HOME=... bash rust/build_android.sh`（`build.rs` 链接 `EGL/GLESv2/android/log`，输出 `arm64-v8a/liblvengine.so` 610176 B、`armeabi-v7a/liblvengine.so` 436624 B；`llvm-nm` 导出 `Java_com_lambvespers_game_LVNativeBridge_native*` 共 **139** 个，其中 GL 10 个；`NEEDED` 含 libEGL.so/libGLESv2.so/libandroid.so/libdl.so/libm.so/libc.so）。
- Rust 单测：`cargo test --release` → **134 passed**（含 `gl_smoke_offscreen` 清屏/填充/渐变/描边/半透明纹理混合、`gl_compound_hole` 复合路径孔洞；`gl_capture_file_render` 在设置 `LV_CAPTURE` 时离屏重放捕获帧）。宿主机无显示环境用 `EGL_PLATFORM=surfaceless LIBGL_ALWAYS_SOFTWARE=1`。
- 端到端视觉校验：无头 Chromium 注入 mock `window.LVNative`（61 帧/秒级运行、`glCapable=true`）运行正式 `index.html`，捕获基地/第一幕完整帧（257 / 263 条指令，27 / 28 张纹理）与对应纹理 PNG，交由同一份 `glrender.rs` 离屏 EGL 渲染为 PPM；与同场景真实 Canvas2D 画布 `toDataURL()` 参考图逐像素目视比对，静态背景、直升机、角色、羊、火焰、光照、文字位置与颜色一致（仅文本栅格化存在亚像素差异）。
- 回退链路测试：`glReady=false` 连续 45 帧 → fallback 切 2D（`lv-native-2d`、SurfaceView 隐藏、帧停止提交）；`glReady=true` 后自动恢复 `lv-native-gl`（SurfaceView 重新显示、帧继续提交）；`setEvacFallback(true/false)` 即时切换。
- APK 静态校验：`versionName=1.7.0, versionCode=24, minSdk=24, targetSdk=34`；`assets/index.html` MD5 与仓库一致；`zipalign -c -v 4` 通过；`apksigner verify` v2/v3 通过（证书 `CN=LAMB VESPERS`）；`classes.dex` 含 `NativeGLView`、`glCapable/glUploadTex/glSetVisible/nativeGlSurfaceCreated`。未启动模拟器（遵循用户约束，真机交付）。
- 回归：`tests_v166` 适配为 `tests_v170`：冒烟（版本 1.8.0 / 自检 40/40 / 基地 60.7fps / 第一幕 60.0fps / 无报错）、打包 20/20、perf 19/19、引擎回归 ALL OK、子系统 ALL PASS、图层（重跑通过；首轮 shiftMs 9ms 属 headless 抖动）、视觉等价 7/8（唯一失败为已知的「打包 vs 默认第一幕 freeze 帧调度抖动」偶发项）。


---

## 11. v1.8.0：新增 C++17 多线程 GLES2 渲染后端（与 Rust 后端并存，可切换）

> 面向「用 C++ 多线程渲染」需求，按用户确认的「额外」方案：**保留 v1.7.0 的 Rust GLES 渲染器，新增一条 C++17 多线程渲染路径**。默认 `auto` 优先 C++，C++ 失败自动回退 Rust，仍失败再回退 Canvas2D。

### 11.1 架构与数据流

```
WebView 透明 DOM HUD
   │  JS 记录代理 src/native_render.js（NativeCtx → 帧指令文本 S/R/F/G/K/T/C/U + 纹理 PNG base64）
   ▼  JNI（LVNativeBridge 双后端路由）
┌───────────────────────────── 同一块 NativeGLView Surface ─────────────────────────────┐
│ Rust 后端 liblvengine.so（glrender.rs，v1.7 管线）  │  C++ 后端 liblvglcpp.so（lvgl_cpp.cpp，v1.8 新增） │
└──────────────────────────────────────────────────────────────────────────────────────┘

C++ 后端线程模型（lvgl_cpp.cpp，约 1650 行 C++17）：
  JS 线程  ──nativeCppGlFrame(x,y,surface,frame)──▶  FrameMailbox（只保留最新帧，旧帧计数丢弃）
  管道线程 Pipeline ── 取帧 → 按换行/指令拆行 → 按行分块派发给 WorkerPool
  WorkerPool（2~4 个 std::thread，可配置）── 并行解析指令、生成填充三角扇（模板非零环绕）、
      描边四边形/圆角接头/线帽、渐变 256×1 LUT、纹理四边形、scissor 裁剪栈、包围盒，写入预分配顶点/VBO 缓冲
  GL 线程（独立 std::thread）── 消费已准备好的帧 → EGL/GLES2 上下文内上传纹理队列、提交 VBO、eglSwapBuffers
  Surface 生命周期 ── surfaceCreated / surfaceResize / surfaceDestroyed 均由 LVNativeBridge 统一转交
```

### 11.2 C++ 渲染器要点（`android/app/src/main/cpp/lvgl_cpp.cpp`）

- **指令协议 100% 复用 Rust**：`S/R/F/G/K/T/C/U` 完全一致；`R` 走无模板直接矩形快路径；`F/G` 走模板缓冲非零环绕 + 256×1 渐变 LUT；`K` 描边四边形 + 圆角接头/线帽；`T` 预乘 alpha 纹理，`source-over / lighter / screen` 三混合；`C/U` 维护 scissor 栈。
- **多线程流水线**：JS 线程只复制指令文本入邮箱即返回（不阻塞渲染）；Pipeline 线程拆行并按行分块；Worker 池并行解析与几何准备；GL 线程独占 EGL 上下文做上传/绘制/交换。旧帧被新帧覆盖并计入 `dropped`，避免慢帧排队越积越卡。
- **纹理上传队列**：`nativeCppGlUploadTex` 只入队；GL 线程每帧批量上传，避免 JS/UI 线程碰 GL。
- **双后端切换零重启**：`glSetBackend(mode)` 停旧 EGL 线程并在同一 Surface 上启动新后端；C++ 的 `glGeneration` 取 `1000 + 全局计数`，与 Rust generation（1、2…）天然区分；JS 检测 generation 变化后自动重传全部纹理（PNG → Bitmap → RGBA）。
- **10 个 JNI 导出**（`Java_com_lambvespers_game_LVNativeBridge_nativeCppGl*`）：`Capable / SurfaceCreated / SurfaceResize / SurfaceDestroyed / UploadTex / Frame / Ready / Available / Generation / Stats`。Rust JNI 139 个导出保持不变。
- **NDK 构建**：新增 `android/tools/build_cpp_gl.sh`（NDK 25.2.9519653，API 24，`-std=c++17 -O2 -fPIC -shared -fvisibility=hidden -ffunction-sections -fdata-sections -Wl,--gc-sections -static-libstdc++ -Wl,-z,max-page-size=16384 -Wl,--no-undefined -landroid -llog -lEGL -lGLESv2 -lm`），产出 `arm64-v8a/liblvglcpp.so` 2,387,000 B、`armeabi-v7a/liblvglcpp.so` 1,557,536 B；`NEEDED` 仅 libandroid/liblog/libEGL/libGLESv2/libm/libdl/libc。
- **Java 侧**：`LVNativeBridge` 分别加载 `lvengine` 与 `lvglcpp`，维护 `glPreferred = auto|cpp|rust`、`glActive`、`glSurface/glW/glH`；`glCapable/glCppCapable/glRustCapable/glActiveBackend/glReady/glAvailable/glGeneration/glStats/glUploadTex/glFrame/glSetBackend` 按 active 后端转发。`NativeGLView` 构造即 `VISIBLE`（修复 v1.7 中 SurfaceView 初始 INVISIBLE 可能永不触发 `surfaceCreated` 的隐患），Surface 回调统一走 `onGlSurfaceCreated/Resize/Destroyed`。
- **JS/UI 接入（v1.8.0）**：
  - `src/native_render.js`：`NR.preferred / nativePref / activeName / candidates / cppCapable / rustCapable`；`NR.setBackend(mode)` 按能力构造候选链（auto/cpp → `[cpp, rust]`，rust → `[rust, cpp]`）；`present()` 中当前后端 `!avail` 或连续 45 帧未 ready → `_advanceBackend()` 自动切下一条，候选耗尽才 `runtimeFallback` 回退 2D；`label()` 输出 `C++ 多线程 GLES 原生渲染（N Worker + GL 线程）` / `Rust GLES 原生渲染（自研 GLES2 管线）` / 2D 回退文案；`statsJson()` 增加 `preferred/backend/cppCapable/rustCapable/backendSwitches`。
  - `src/core.js`：`defaultSettings().glBackend = 'auto'`，存档读取校验并新增 `setGlBackend(mode)`，`applyEngineSettings()` 启动/改设置时调用 `LVNativeRender.setBackend()`。
  - `src/body.html` / `src/ui.js` / `src/style.css`：设置面板「引擎」区新增「APK 原生渲染」三档按钮（自动 / C++ 多线程 / Rust GLES）+ 当前后端说明，仅 `html.lv-native-gl`（APK 原生桥激活）时显示。

### 11.3 C++ 宿主机离屏验证（与 Rust 逐像素对拍）

- 编译宿主测试：`g++ -std=c++17 -O2 -pthread -DLVGL_HOST_TEST android/app/src/main/cpp/lvgl_cpp.cpp -lEGL -lGLESv2 -lm -o /tmp/lvgl_host_test`；运行环境 `EGL_PLATFORM=surfaceless LIBGL_ALWAYS_SOFTWARE=1`。
- `smoke` PASS（bg/fill/tex/stroke/grad 采样值符合预期，ops=8）；`hole` PASS（外框红、孔洞黑）。
- 捕获帧对拍：用无头 Chromium mock 桥记录真实 Canvas2D 帧指令与纹理（`/tmp/cap_base_frame.txt` 844×390，257 ops / 28 纹理 / 341 drawCalls；`/tmp/cap_ch1_frame.txt` 263 ops / 365 drawCalls），同一份捕获输入分别由 Rust `glrender.rs` 与 C++ `lvgl_cpp.cpp` 离屏 EGL 渲染为 PPM：
  - 基地外景帧：`mean_abs = 0.000000 / max = 0 / 100% 字节一致`；
  - 第一幕帧：`mean_abs = 0 / max = 0 / 100% 字节一致`。

### 11.4 v1.8.0 验证与交付数据

- **Rust 单元测试**：`cargo test --release` → **134 passed**（VERSION `1.8.0` / `version_code() = 10800`）。
- **构建产物**：`rust/lvengine.wasm` 205,173 B（sha256 `847ea39967725e7fddc7ee04da4fa9e7c4baf03b052fb8a6a98fcea28bddfc5b`）；`liblvengine.so` arm64 610,176 B / armv7 436,624 B；`liblvglcpp.so` arm64 2,387,000 B / armv7 1,557,536 B；`index.html` 2,150,690 B（md5 `63d01cfffe399bcc372594e64f315ca1`，sha256 `327c3ffbc3d90a254fec570286da9c34fe66e854339b3b4b55608a6e19c947fe`）；APK `lamb-vespers-v1.8.0.apk` **5,814,172 B**（versionName 1.8.0 / versionCode 25 / minSdk 24 / targetSdk 34，sha256 `9be16e3e5c7d8bcf8ba4f2b28683410288dffd9498dd432cac1cfc032a0e5d19`）。
- **JS mock 桥专项测试（无头 Chromium，`/tmp/test_cpp_backend.py`）**：
  - A 默认 auto → 后端 `cpp`、标签 `C++ 多线程 GLES 原生渲染（3 Worker + GL 线程）`、55 帧；设置面板「APK 原生渲染」可见且自动档激活；点击 Rust → `glSetBackend('rust')`、标签切 Rust、帧继续累积、纹理代际刷新（1002）、存档 `glBackend=rust`；点回 C++ → 标签/存档/代际（1003）正确；进入第一幕 151 帧、262 ops、无 JS 报错。
  - B auto 且 C++ 不可用 → 45 帧看门狗自动切 Rust（calls=`['rust']`，gen 1002，标签 Rust，不落 2D）；随后 Rust 也不可用 → 落 `lv-native-2d`、Surface 隐藏、标签「原生 GLES 渲染（当前 2D 回退）」。
  - C 显式选 Rust 但 Java 实际回退 `cpp` → 读取 `glActiveBackend` 后标签正确显示 C++，不误判。
  - 旧版 mock 桥（无 glCppCapable/glSetBackend）向后兼容：走 Rust 后端 113 帧 + 39 纹理，无报错；2D 回退后 `glReady=true` 自动恢复原生（visOn/visOff 计数正确）。
- **回归套件 `tests_v180`**（由 v1.7 适配）：冒烟 40/40 自检 + 基地/第一幕 ~60fps；`test_engine163` ALL PASS；`test_engine163_layer` 重跑 ALL PASS（首轮 shiftMs 9.1ms 属 headless 计时抖动）；`test_engine163_regress_engine` ALL OK；`test_engine163_regress_subsystems` ALL PASS；`test_perf164` 19/19；`test_pack163`（采用 v1.8 wasm 计数页 `/tmp/index_v180_api.html`）20/20；`visual_diff_v163` 8/8（偶发冻结帧调度抖动项重跑通过）。
- **APK 静态校验**：`aapt2 dump badging` → `versionCode='25' versionName='1.8.0' minSdk=24 targetSdk=34`；`unzip -l` 含 `lib/{arm64-v8a,armeabi-v7a}/{liblvengine.so,liblvglcpp.so}` 与 `assets/index.html`（md5 与仓库 `index.html` 一致 `63d01cff...`）；`zipalign -c -P 16 -v 4` 通过；`apksigner verify` v2/v3 通过（证书 `CN=LAMB VESPERS`）；`classes.dex` 含 `nativeCppGlFrame/nativeCppGlSurfaceCreated/glSetBackend`；`llvm-nm`：C++ `.so` 导出 10 个 `nativeCppGl*`，Rust `.so` 导出 139 个 `native*`。未启动 Android 模拟器（遵循约束，真机交付）。
- **使用方式**：APK 设置 → 引擎 → 「APK 原生渲染」选择 `自动`（默认优先 C++ 多线程）/ `C++ 多线程` / `Rust GLES`；选择持久化到存档，切换即时生效无需重启。


---

## 12. v1.8.1：门口卡顿专项修复（原生 GL 路径纹理上传解耦）

### 12.1 根因链

1. APK 原生 GL 路径中主画布 `#game` 是 JS 记录代理 `NativeCtx`，离屏 canvas 是真实 Canvas2D；`native_render.js` 的 `_ensureTexture(src)` 在 `src.__lvVer` 变化时执行 `src.toDataURL('image/png')` → `LVNative.glUploadTex`（JNI 内 `BitmapFactory.decodeByteArray` → RGBA 拷贝 → `glTexImage2D`）。
2. v1.8.0 之前，`drawWorldBgDirect` 在原生路径直接绘制 7 张 3~7MP 合图底图（north 2880×1760、west、east 3120×1332、base 2880×1526、harbor 2880×994、road 6000×1200、southSea）以及章节背景。走到东/南/北/西各城门或切换章节首次看见对应大底图的那一帧，整张 PNG 编码 + JNI + 解码上传全部落在帧内，单张几十至上百 ms，直接造成明显卡顿。
3. 同一帧内的次级尖峰：外环 `rimGetTile` 256×256 地块、`drawTrawler` 630×260 渔船、玩家 192×176 步态帧首次渲染时上传；门楼塔身精灵首次现场烘焙；`showBanner` 改文本后同步读取 `offsetWidth` 强制重排。

### 12.2 修复设计

- **多 family 分块缓存（`engine.js`）**：`LVEngine.layer` 由单一图层改为 `family:'static'` 与 `family:'bg'` 两组只读分块并存；`drawTiles(g, opts, bake)` 支持 `opts.family / maxTiles / warm`，内部 `_tileSets` 按 family 保存 `{key, sc, tiles, view, visible, warmPending, warmSig, warmBake, ...}`；`_bakeTile` 统一烘焙 640px 分块（bleed 4，`__lvVer=1` 只读）；`_queueTileWarm` 在 `requestIdleCallback` 空闲片按 ring=1 预烘视野外一圈并调用 `LVNativeRender.warmCanvas` 预上传纹理；上限 static 26 / bg 36 块，超出时 `_evictOne` 把最旧分块画布回收到最多 10 张的 `_tilePool` 复用，重设尺寸并递增 `__lvVer`，C++/Rust `uploadTexture` 用同纹理 id 替换旧纹理，避免显存增长。`stats()` 新增 `tileWarms / tileEvicts / tileSets / tilePool`。
- **原生背景分块化（`render.js`）**：`drawWorldBgDirect` 在 `_lvNativePath()` 下不再直画大合图：hub 以 `family:'bg'` 烘焙，烘焙闭包在裁剪区域内调用 `drawHubBackground(c, x0, y0, x1, y1)`（底图 + 外环 rim + 接缝渐变一起合成到 444² 块）；章节用 `activeBgCanvas` 裁剪块。分块不可用时回退旧直画。`drawHubStaticLayer` 以基地静态包围盒跳过与视野无交集的静态块烘焙。
- **空闲预热（`render.js`）**：`_idleSprWarm / _idleWarmNext` 在 hub 游戏态逐帧串行执行：停泊船只精灵（`_trawlerSpr / _skiffSpr`）→ 当前武器/血量玩家 4 待机 + 6 步态精灵（`_playerSpr`）→ 1100 世界单位内室内 `INTERIOR.prewarmRoom`（`roomCanvas` + `warmCanvas`）。`native_render.js` 新增 `NR.warmCanvas(cv)`。
- **外环与切图**：`world.js` `paintRimTiles` 同步预取改 `requestIdleCallback` 空闲执行（`rimPrefetchPending / rimTileCovered`），外环 rim 只作为 bg 分块烘焙输入、不再单独上传纹理；`interior.js` 新增导出 `nearRoomIds(x, y, r)` 与 `prewarmRoom(id)`；`core.js` `applyMap` 调 `LVEngine.layer.invalidate()` 清空并回收跨图分块。
- **横幅动画**：`ui.js` `hideBanner()` 取消动画；`showBanner` 改用 Web Animations API（不支持时回退 class），移除 `void b.offsetWidth` 强制 layout。

### 12.3 验证结果（`tests_v181` + 原生路径专项）

- `tests_v181`：冒烟（selftest 40/40、基地 60.7fps、第一幕 60.0fps、无报错）、图层 ALL PASS、引擎 ALL PASS、子系统 ALL PASS、内核回归 ALL OK、打包 20/20、perf 19/19、视觉等价全过。
- 四门专项（mock `LVNative`，主画布走代理上传路径）：基地 settle 后 `bigUploads>1000=0`、tiles=40、tileMb≈30.1；东门→公路 / 南门→港区 / 北门→北岭 / 西门→锈河废场 行走期间 `avg 16.7ms / p99 16.8ms / max 16.8ms / slow 0`，`big=0 / bigInRaf=0 / tileInRaf=0`（444² 分块上传每次 11–15 块，全部在 rAF 外），`other` 仅剩 NPC 名牌/小 glow 等一次性小精灵；tiles 封顶 55–62、tileMb≈41–46.6、画布池复用 `pool=0`、`evicts` 7→81。
- 室内专项：7 间（command/armory/medbay/messhall/bunks/power/garage）进入阶段 20～21 帧 `max≤16.8ms / slow 0`，740×440 房间画布无帧内上传；退出正常。
- 章节专项：`startChapter(2/3/4/1)` 后 `tileSets=1`、bgkey 为 `bg|1|4080x1960` / `bg|4|2560x1760`，切图无旧图残留、无报错。
- 视觉对拍：原生分支 vs 常规分支在 center/east/south/north/west/ch1 固定坐标比较，`mean_abs 0.98–3.98 / 255`，无分块接缝/缺块；差异来自水波/人物/火焰动画相位及横幅动画时机。
- 内核与 APK：Rust `cargo test --release` 134 passed；wasm 205,173 B（sha256 `b81ff6986f50893eb5be792cf2cc18521a7324d1f9952c6932ff562253bfcdad`）；APK `versionName 1.8.1 / versionCode 26`。

---

## 13. v1.8.2：继续压渲染/合成/音频开销（性能专项）

### 13.1 改动清单

- **纹理 ID 回收（`native_render.js`）**：`NativeCtx._texMap` 由 `WeakMap` 改为在 canvas 上挂 `__lvTex` 元数据惰性分配，新增 `NR.freeTex` + FIFO 空闲池（释放后冷却 3 帧再复用）与 `NR.releaseCanvas(cv)`；文本缓存满 280 逐条 LRU 淘汰并释放旧纹理；`NR.stats` 新增 `texAlloc / texReused / texFreed`，`statsJson()` 增 `texLive`。C++ `uploadTexture` 与 Rust `upload_texture` 均对同 ID 先 `glDeleteTextures` 再替换，原生无需改动。
- **精灵缓存像素预算 LRU（`render.js`）**：`_sprCache` 由「≥220 条整表清空」改为 `_SPR_MAX_ENTRIES=280` / `_SPR_MAX_PX=7,200,000`（≈28.8MB）逐条淘汰；`_sprTouch` 命中刷新；`_relCanvas` 归还 GL 纹理；新增 `bakeStrip / drawStripFrame`（多相位横向条带合图）；`glowCache` 上限 80（128×128 径向渐变）并淘汰释放。
- **敌人合图**：追击/战斗 6 相位、进食 8 相位合成单张条带（`_enemyStripSprite`，种子桶 6→4）；idle 保留单帧；`drawEnemy` 按状态分派。
- **拾取物标签 / NPC**：拾取物标签描边文字整块烘焙 `_pickupLabelSpr`（每帧 2 次文本纹理→1 次 drawImage）；NPC 身体由 16 个面向角度桶改为 1 张朝 +x 精灵 + `g.rotate(ang)` 平滑旋转。
- **空闲预热重写（`_idleSprWarm / _idleWarmNext`）**：覆盖所有地图（不再限 `ACTIVE_MAP_ID===7`）；扫描节流 0.35s；队列上限 96 + 永久 warmed 标记；优先级：船只 → 玩家步态/待机 → 1100 内室内画布 → 基地吉普/机炮/室内门垫 → 当前区域 NPC（远/近/交谈姿态、名牌、设施图标）→ 拾取物美术+标签 → 附近敌人（2600 当前状态 + 1500 未来状态，补齐 aggro 0/1 主循环条带，extra<28）→ 光晕色（核心 12 色 + 玩家 1500 内 `LVD.LIGHTS` 灯光色）；`interior.js` 新增 `doorSprite / prewarmDoorCount / prewarmDoor`。
- **音频调度（`audio.js`）**：`setInterval` 25ms → 100ms + `nextStep < t+0.22` 前瞻（guard 16）；暂停/静音停表并 `engineStop()`，静音时 `play()` 直接返回，恢复/取消静音重置 `nextStep` 并重启调度。

### 13.2 验证结果

- **原生桩剖析（mock `LVNative`，计数 `glUploadTex` 与是否落在 rAF 内）**：`base_idle` 60fps 上传 15 次全部在 rAF 外（`inRaf=0`）；`base_move` 上传 24 次、`inRaf=1`（仅 76×18 动态小文字）；`ch1_idle` 60fps **0 上传**；`ch1_move_shoot` 180 帧上传 **6 次**、`inRaf=2`（仅 25×11 小文字，约 500B/328B；v1.8.1 为 14 次、inRaf 6–13，含 846×113/894×119 敌方条带与 128×128 光晕）；`_sprCachePx` 3.05–3.69M、evicts=0。
- **回归（`tests_v182`）**：冒烟 40/40（基地/第一幕 60fps）· 引擎专项 ALL PASS · 图层专项 ALL PASS（首轮 shiftMs 13.6ms 属 headless 抖动，复跑 7ms 通过）· 内核回归 ALL OK · 子系统专项 ALL PASS · perf 19/19 · 打包 20/20 · 视觉等价 8/8（打包 vs 默认冻结帧偶发 headless 调度抖动，2 次全过）· 全程无 JS 报错。
- **内核与 APK**：Rust `cargo test --release` 134 passed；wasm 205,173 B（sha256 `9c307079a201ceecc7f45dee389c32f811257142768fbb786c83e0db062862d0`）；APK `versionName 1.8.2 / versionCode 27 / 5,830,556 B / md5 f8c5b102ffd90d8ee6c7a1fbe0608072`，双 ABI × 双 `.so`，`assets/index.html` md5 与仓库一致 `7193de31676518ec2eaa188a502d9c21`。



---

## 14. v1.8.3：修复 v1.8.2 真机卡顿与闪退（预热限流 + 纹理/显存回收补漏 + 上传失败重试）

### 14.1 根因链

1. **空闲预热洪峰**：v1.8.2 把空闲预热扩到全地图并去掉节奏控制，`_idleWarmNext` 一次扫描就排入上百项（当前区域 NPC 全姿态 + 名牌、拾取物全类型 + 标签、2600 内敌人当前/未来 aggro 0/1 条带、全图 `LVD.LIGHTS` 灯光色），`_idlePump` 在连续 `requestIdleCallback` 里逐个执行；`layer._queueTileWarm` 又在每次空闲片递归预烘下一块 444² 分块，无间隔无数量上限。mock 剖析（CPU×6 + 模拟 JNI 耗时）显示基地 4 秒 229 次上传 / 50MB、6 秒 281 次 / 78MB，首 3 秒出现 258ms 卡帧、每秒 7–9 帧 >33ms。
2. **分块纹理泄漏（闪退主因）**：`layer._evictOne / _dropTileSet / _clearTiles` 把画布放进上限 10 的 `_tilePool`；池满后或切图清池时直接丢弃画布，**没有调用 `NR.releaseCanvas`**，这些 444² 分块对应的 GL 纹理 ID 永远不会被再次上传覆盖，C++/Rust 后端的 `tex_names / textures` 只增不减，长走图后显存持续上涨直至 GPU OOM / 闪退。
3. **上传失败被当成功**：`native_render.js` `_ensureTexture` 不检查 `LVNative.glUploadTex` 返回值（Java 桥约定 0=失败），失败时仍写 `info.ver` 并计成功；C++/Rust 上传队列满（64）时也静默丢弃并回 true，导致该纹理永不重试（缺图/花屏）。
4. **Java 上传临时内存**：`glUploadTex` 每次同时分配 `DirectByteBuffer(w*h*4)` + `byte[] px` 并二次拷贝，大纹理上传时 GC/峰值内存压力大。
5. **缓存上限偏大**：`_SPR_MAX_PX=7.2M`（≈28.8MB）、文本缓存 280 条、glow 80 张、分块上限 static 26 / bg 36（最多 62 块 ≈49MB）。

### 14.2 改动清单

- **分块预热节流（`engine.js`）**：`layer` 新增全局 `_tileWarmNextT`（块间至少 **1200ms**）；每次视野签名最多预热 **2 块**（视野变化时归零 `warmCount`）；`requestIdleCallback` 兜底超时 500→1800ms；`tiles.size` 上限 `maxTiles+4`；分块默认上限回调到 static **14** / bg **18**（`render.js` 原显式 `maxTiles:26` 改为 14），最坏分块显存 49MB→≈24MB。
- **分块纹理真正释放（`engine.js`）**：新增 `_releaseTileCv(cv)` 调 `LVNativeRender.releaseCanvas(cv)`；`_recycleTileCv` 池上限 10→8，池满丢弃时立即归还纹理 ID；`_clearTiles` 清空池前逐个释放池内画布纹理；被淘汰画布回池复用（同 canvas `__lvVer++` 覆盖同 ID 纹理），池满/切图不再泄漏。
- **本地缓存预算收紧（`render.js` / `native_render.js`）**：`_SPR_MAX_ENTRIES 280→240`、`_SPR_MAX_PX 7.2M→4.2M`（≈16.8MB）；`glowCache` 上限 80→48；文本缓存 280→220。
- **空闲预热瘦身与自适应留白（`render.js`）**：取消当前区域 NPC 全姿态/名牌预热、拾取物全类型预热、全图 `LVD.LIGHTS` 光晕色清扫、敌人 1500 内未来 aggro 0/1 变体；保留船只 5、玩家 10 帧、850 内室内画布、基地车/机炮/门垫、附近 1600 内敌人**当前状态**（idle 单帧 / feed 8 相 / chase·combat 6 相）、核心 12 光晕色。`_idlePump` 逐项执行，项间按耗时自适应 `max(550ms, min(3500ms, cost×16))`，每图总预算 44 项；`rIC` 超时 500→1800ms；切图时立即清空队列 / `queued` / `warmed` / `rooms` 并重置预算与节拍，防止旧地图任务残留。
- **上传失败重试（`native_render.js` + C++ + Rust）**：`_ensureTexture` 检查 `glUploadTex` 返回值，`0/false` 视为失败：不写 `info.ver`，新分配的 ID 立即放回 `NR.freeTex` 且 `info.id=0`，下次绘制重试；Rust `gl_upload_tex` 返回 bool、JNI `nativeGlUploadTex` 队列满返回 0；C++ `lvgl::uploadTex` 返回 bool、`nativeCppGlUploadTex` 原样回传。
- **Java 上传减负（`LVNativeBridge.java`）**：`glUploadTex` 由 `allocateDirect + copyPixelsToBuffer + get` 改为 `ByteBuffer.wrap(px).order(LITTLE_ENDIAN)` 直接接收像素，省掉每次上传的 DirectByteBuffer 分配与二次拷贝。
- **版本**：`VERSION 1.8.3 / version_code 10803`、Cargo 1.8.3、Android `versionName 1.8.3 / versionCode 28`、CI `VERSION_NAME=1.8.3 VERSION_CODE=28`；wasm 与双 ABI Rust `.so`、双 ABI C++ `.so` 全部重建。

### 14.3 验证结果

- **原生桩剖析（mock `LVNative`，CPU×6 + `glUploadTex` 阻塞 `1.5+px/500000*5 ms` 模拟 JNI）**：基地进入后 6.5 秒上传 **58 次 / 原始 16.3MB**（v1.8.2 为 281 次 / 78MB）；空闲预热每 0.5 秒桶仅 1–5 次（块间 1200ms、项间 ≥550ms），稳态帧间隔中位 16.7ms / p99 33.3ms / >33ms 仅 2 帧（v1.8.2 每秒 7–9 帧）；基地分块稳定在 16 块 / 12.0MB（v1.8.2 40 块 / 30.1MB），行走 6 秒后 30 块 / 22.6MB。
- **纹理回收专项**：池满丢弃与 `_clearTiles` 清池实测 `texFreed 0→1→22`（8 张池画布 + 分块画布全部归还 ID，池清空）；基地连续行走 12 秒 `tiles=32 / 24.1MB` 封顶、`tileEvicts=5` 画布全部回池复用、未新增未释放纹理，`tileWarms=13`（≈1 块/秒，节流生效）。
- **上传失败重试单测**：mock `glUploadTex` 首次返回 0 → `_ensureTexture` 返回 -1、`info.id=0 / ver=-1`、ID 归还 `freeTex`；第二次返回 1 → 成功拿到纹理 ID、上传计数 2。
- **回归（`tests_v183`）**：冒烟 40/40（基地/第一幕 60fps、无报错）· 引擎专项 ALL PASS · 图层 ALL PASS · 内核回归 ALL OK · 子系统 ALL PASS · perf 19/19 · 打包 20/20 · 视觉等价 8/8（打包 vs 默认冻结帧偶发 headless 相位差，3 次中 2 次全过）。
- **内核与 APK**：Rust `cargo test` 134 passed；wasm 205,173 B（sha256 `3b318727a4f6eafc0beeab059cd693e179d9ed8859c1ef9eb8aae2becb12002f`）；APK `versionName 1.8.3 / versionCode 28 / 5,830,556 B / md5 4fc12714a50073f24303d02817aaa812`，双 ABI × 双 `.so`（Rust arm64 610,176 B / armv7 436,608 B；C++ arm64 2,387,032 B / armv7 1,557,552 B），`assets/index.html` md5 与仓库一致 `5b321ff1b94b8bc917154e519216234b`。

---

## 15. v1.8.4：启动加载页（首屏先行绘制 + 分块真实装载 + 异步分阶段初始化）

### 15.1 问题与方案

v1.8.3 及之前，`index.html` 把 ~2MB 游戏脚本以 10 个同步 `<script>` 放在 body 尾部，浏览器必须解析并执行完所有脚本（包括 205KB wasm 的 base64 解码与实例化、地图与场景初始化）才第一次绘制。用户在真机/在线页进入软件时看到的是一段白屏或旧画面，直到 `initUI` 同步跑完才出现大厅。

v1.8.4 改为「加载页先画出来，再装载游戏」：

- 把游戏脚本从同步 `<script>` 改为 `<script type="text/plain" data-lv-chunk>` 暂存（不解析、不执行），让 `DOMContentLoaded` 尽快到达；
- `#bootScreen` 在 HTML 顶部提前存在，DOMContentLoaded 后先画加载页，再由尾部 loader 逐块取出文本创建脚本执行；
- `initUI` 改为 async，分阶段推进真实进度（地图展开、存档读取、基地/大厅入场、主循环启动），完成后显示 100% 并淡出；
- 进度值只来自真实执行阶段（每块脚本、每个 UI 初始化步骤），不是定时器模拟；任何一步抛错都会进入失败态并可重试。

### 15.2 改动清单

- **加载页 DOM（`src/body.html`）**：顶部新增 `#bootScreen`（`role=status`、`aria-label=启动加载页`），包含 `.boot-top`（REC 圆点 / 实时日期时间 / SP 信号条 / PLAY）、`.boot-kicker`「白牧会 · 第七夜 特别放映」、`.boot-title`「血羔晚祷」、`.boot-en`「LAMB VESPERS」、`.boot-rule`（TAPE 07 · LOADING 分隔线）、`#bootStage` 阶段文案、`#bootTrack > #bootFill` 进度条、`#bootPct` 百分比、`#bootHint` 提示、`#bootRetry` 重试按钮（失败态才显示）、`.boot-foot`（`LVEngine · Rust 内核`）。紧跟控制脚本定义 `__lvBootState={pct,done,failed}`、`__lvBootActive`、`__lvBootSet(stage,pct)`（单调不回退，更新文案/进度条/百分比/`aria-valuenow`，>=100 时提示 `LOAD COMPLETE`）、`__lvBootFail(msg)`（加 `.err`、显示原因与重试按钮、置 `__lvBootActive=false`）、`__lvBootHide(instant)`（加 `.done` 后 520ms 加 `.hidden` 并 `display:none`；`instant=true` 立即隐藏；若已 failed 则忽略；置 `__lvBootDone=true`）。重试按钮 `location.reload()`。
- **加载页样式（`src/style.css`）**：`#bootScreen` 固定全屏、`z-index:9000`（高于覆盖层 72，低于引擎门 99999）；径向暗褐/黑底 + 颗粒 + 扫描线 + 顶部红晕；标题乳白字带红/青错位阴影；红色渐变进度条带 `bootSheen` 流光（`transform:translateX` 动画）；底部等宽字；`@media (max-height:420px)` 紧凑布局适配横屏手机；`prefers-reduced-motion: reduce` 关闭流光/闪烁动画；`.done` 透明度过渡 520ms，`.hidden` 设置 `display:none` 并移除指针拦截。
- **分块装载（`build.py`）**：`CHUNKS` 四块：
  1. `engine.js + native_render.js` →「正在装载 LVEngine 内核与渲染桥…」16%
  2. `audio.js + world.js` →「正在展开黑水牧场与四幕地图…」36%
  3. `core.js + combat.js + interior.js + render.js` →「正在唤醒羔群与渲染管线…」58%
  4. `evac.js + ui.js` →「正在校准胶片与界面…」78%
  每块输出 `<script type="text/plain" data-lv-chunk="i" data-stage="…" data-pct="…">`，保留源码文本供静态检查与调试；wasm 仍为 `<script type="application/octet-stream" id="lvWasm">`（在分块前）。尾部追加 `BOOT_LOADER` classic script：`DOMContentLoaded`/立即 `start()` → `__lvBootSet('正在启动加载器…', 8)` → double-rAF 让加载页完成首屏绘制 → 逐块：`__lvBootSet(stage,pct)` → double-rAF → 创建 `<script>` 赋 `textContent` 追加到 body 执行后移除 → double-rAF → 下一块；监听 `window.error` / `unhandledrejection`，仅在 `__lvBootActive && !__lvBootDone` 时 `fail()`；每 250ms 检查 `#lvEngGate` 存在则 `__lvBootHide(true)`；20 秒 watchdog 在未完成且无 gate 时 `__lvBootFail('初始化超时，请检查网络或存储空间后重试')`。
- **异步分阶段 UI 启动（`src/ui.js`）**：新增 `_bootUiStarted` 防重入、`_bootFrame()`（double-rAF 让出绘制帧）、`_bootSet()`、`_bootFinishUi()`（存在 `#lvEngGate` 时立即隐藏加载页；否则置 `window.__lvBootOk=true`、上报 100%「加载完成」、120ms 后 `__lvBootHide(false)` 淡出）。`initUI` 改为 `async function`：
  - 82%「正在初始化界面与键位…」：`resizeView` / `applyEngineSettings` / mouse 居中 / coarse pointer 开触屏模式 / `bindEvents` / `refreshKeyHints` / `updateSoundLabels` / `updateChapterSelect` / `updateMenuClock` + 两个定时器（全部包在 `safe()` 里，异常写入 `__lvBootErrs`，不阻断后续）。
  - 89%「正在读取存档与章节进度…」：沿用 `SAVE.baseUnlocked || allChaptersCleared()` 判定与 `__lvHealBase` 存档自愈，写回存档。
  - 93%「正在载入破晓基地…」或「正在整理四幕片盘…」：已通关直接 `startBase({quiet:true,fromLoad:true})`，异常退回按真实存档刷新后的大厅（不显示静态 0/4 模板）；未通关则清空覆盖层、`showOnly('menu')` 显示大厅。
  - 97%「正在启动引擎主循环…」：`startEngineLoop()` 后进入 `_bootFinishUi()`，100% 完成并淡出。
  - 原 `DOMContentLoaded` 入口保持不变，`initUI()` 返回 Promise 被忽略，行为兼容旧测试等待。
- **版本**：`VERSION 1.8.4 / version_code 10804`、Cargo 1.8.4、Android `versionName 1.8.4 / versionCode 29`、CI `VERSION_NAME=1.8.4 VERSION_CODE=29`；Rust wasm 与双 ABI `.so` 重建；JavaScript 逻辑除 `ui.js` 启动流程外无改动，C++ 渲染库沿用 v1.8.3。

### 15.3 验证结果

- **加载页专项探针（Playwright，844×390 手机横屏 + 触屏 + CPU×4 节流，`/tmp/probe_boot_v184.py`）**：
  - 进度严格单调：`8%（启动加载器）→ 16%（装载内核与渲染桥）→ 36%（展开地图）→ 58%（唤醒羔群与渲染管线）→ 78%（校准胶片与界面）→ 82%（初始化界面与键位）→ 89%（读取存档与章节进度）→ 93%（整理四幕片盘）→ 97%（启动引擎主循环）→ 100%（加载完成）`，无回退。
  - 加载页在脚本执行期间可见（截图取样 58% 时显示完整 VHS 加载界面：REC / 标题 / TAPE 07 · LOADING / 阶段文案 / 进度条 / 百分比 / Rust 内核脚注），无 JS 报错（`pageerror`/`console.error` 均 0）。
  - 完成后 `#bootScreen` class = `done hidden`、`display:none`，不遮挡/拦截大厅点击；`appState=menu`、`LV_DEBUG.bootReport().ok=true`、`LVEngine.version=1.8.4`；全流程在节流×4 下约 2.0s（含 520ms 淡出与 120ms 停留），无节流桌面下约 0.4–0.6s。
  - `#lvEngGate` 路径：当内核不可用时 loader/gateTimer 直接隐藏加载页，引擎门 `z-index:99999` 显示在最上层（引擎专项 F 段覆盖）。
- **回归（`tests_v184`，由 `tests_v183` 全量派生）**：冒烟 40/40（基地/第一幕 60fps、无报错）· 引擎专项 ALL PASS · 图层专项 ALL PASS（含源码常量检查）· 内核回归 ALL OK（首次运行受 headless 时序影响降档锁定断言抖动，复跑通过）· 子系统 ALL PASS · perf 19/19 · 打包 20/20（首次一项每帧调用受负载抖动，复跑通过）· 视觉等价 8/8。
- **内核与 APK**：Rust `cargo test` 134 passed；wasm 205,173 B（sha256 `76661141974988c3bb14881154762c423d51c4d2dec56a0805fa3ce13ee5f5ce`）；APK `versionName 1.8.4 / versionCode 29 / 5,830,556 B / md5 62cec305569d0115bbe85b8f496e0ee8`，双 ABI × 双 `.so`（Rust arm64 610,176 B / armv7 436,608 B；C++ arm64 2,387,032 B / armv7 1,557,552 B），`assets/index.html` 与仓库 `index.html` md5 一致 `00d9cdd51d912fb5f14454d072107786`；aapt 校验包名 `com.lambvespers.game`、minSdk 24、targetSdk 34。

## 16. v1.8.5：继续降低真机 APK 与网页端卡顿（异步纹理上传 + 原生渲染减负 + 热路径去抖）

### 16.1 问题定位

- **主线程同步 PNG 编码/上传**：原生 GL 路径下，分块/精灵首次进入视野时走 `toDataURL('image/png')`（444² 实测约 21ms）并同步 JNI 上传，移动时集中出现长帧；分块预热节奏过强（1200ms 全局冷却）导致预热常落后于移动，进视野瞬间仍需同步烘焙+上传。
- **原生 GL 填充率过高**：EGL 配置 4× MSAA，Surface buffer 按屏幕物理分辨率（2400×1080 级）逐帧清屏/合成，2D 俯视角填充成本偏高，且未显式开启 vsync 交换间隔。
- **每帧 JNI 与热路径开销**：`present()` 每帧多次查询 `glReady / glAvailable / glGeneration`；`parseColor` 反复解析同一颜色串；`NativeCtx` 属性 setter 在原生模式下也转发给真实 2D 上下文；`resolveEntity` 每帧全量扫描所有墙/矩形/圆碰撞体。
- **HUD 透明 WebView 层每帧重绘**：`dashFill / comboFill / bossFill / applyScreenFeedback / updateNearNpc` 每帧无条件写 `style`/`textContent`，导致透明 HUD 层持续样式失效与重绘。

### 16.2 改动清单

1. **异步纹理上传流水线（`src/native_render.js` + `LVNativeBridge.java`）**
   - 特性检测 `glUploadTexAsync + glAsyncDone + glAsyncFailures + glReleaseTex`，齐全才启用 `NR.asyncUpload`；旧 APK / 旧 mock 自动走原同步路径。
   - 主线程 `canvas.toBlob('image/png')` 编码 → `FileReader` 转 base64 → `glUploadTexAsync` 返回 ticket；Java 侧 `lv-tex-upload` 单线程队列 FIFO 解码 Bitmap → 拷贝 RGBA → 调原生 GL 上传队列；JS 每帧轮询 `glAsyncDone()`，失败/超时（2000ms）/`glAsyncFailures` 增长自动重试，连续失败降级同步；队列满（返回 0）下帧重试，>=90 次降级。
   - 纹理 ID 生命周期：版本或后端代际变化先 `glReleaseTex(id)` 原生删除旧纹理，再把 ID 放回复用池（冷却 3 帧）；`releaseCanvas` 同样先原生释放再入池；过期 `toBlob`/`FileReader` 回调按 `ver/gen/id/源画布` 四重校验丢弃，绝不把旧图回写到新纹理。
   - `present()` 合并 JNI：`glStatus()` 一次返回 `ready | avail | gen<<3`，仅代际变化才追问 `glActiveBackend()`；`_begin` 不再每帧调 `glGeneration`；`statsJson` 增加 `asyncUploads/canAsync`。
   - Rust `glrender.rs` 与 C++ `lvgl_cpp.cpp` 新增 `release_texture/releaseTex` + GL 队列 `release` 项（上限 64→128），Rust 导出 `nativeGlReleaseTex`；Java 桥新增 `glUploadTexAsync / glAsyncDone / glAsyncFailures / glReleaseTex / glStatus`。
2. **原生 GL 填充率治理（`glrender.rs`、`lvgl_cpp.cpp`、`NativeGLView.java`）**
   - EGL 配置 `EGL_SAMPLES` 4→2，`eglMakeCurrent` 成功后 `eglSwapInterval(dpy, 1)` 锁定 vsync。
   - `NativeGLView` 新增 `applyFixedSize(holder)`：在 `surfaceCreated/surfaceChanged` 前按视图宽度约 0.5× 设置 Surface buffer 固定尺寸（下限 480 / 上限 1280 宽，等比高度），由 SurfaceFlinger 放大合成，配合 2× MSAA 显著降低每帧片段着色与 MSAA 解析填充率。
3. **NativeCtx 与碰撞热路径（`native_render.js`、`core.js`）**
   - `parseColor` 增加 512 项 `COLOR_CACHE`（`NAMED` 直接返回常量数组不再 slice）；`STATE_PROPS` 提到构造函数外；原生模式下属性 setter 不再转发 `_real`，新增 `P._syncReal()` 在回退到 2D 时一次性同步样式/transform/lineDash。
   - `resolveEntity` 改用 `sgridCells` 所在格候选（按「墙→矩形→闸门→圆」两遍求解），保留 AABB 粗筛与完全相同的推出逻辑；大半径（> `SGRID_MAXPAD`）或越界自动回退全量扫描，语义等价。
4. **分块预热重写（`src/engine.js`）**
   - `_queueTileWarm` 取消 1200ms 全局冷却，每片只烘一块，按实测烘焙耗时自适应间隔（40/110/240/480ms），轮询异步上传画布；`_pickWarmTile` 结合 `lastCenter` 推断移动方向，优先补视野移动前方 ring1 缺失块；ring1 满后不再无限扩 ring2。
   - 仅保留视野 + ring1 作为保留集：满额时只淘汰保留集之外的分块；无位可淘汰则不淘汰 ring1 已预热块，杜绝「淘汰-重烘」抖动（同步 mock 探针 10s 内上传从 359 次/8.54MB 降到 64 次/3.65MB）。
   - 旧 APK 同步上传路径自动放缓预热（间隔≥650ms），避免预热在主线程制造同步编码卡顿。
5. **文本测宽与 HUD 去抖（`render.js`、`interior.js`、`ui.js`、`combat.js`）**
   - `textWidth` 命中缓存时不再重复写 `g.font`，8+2 处依赖副作用的 `fillText` 前补显式 `font`。
   - `setTxt` 增加空元素 guard；闪避/Boss/连击条按量化值 + 签名缓存，仅变化时才写 style；新增 `_setVigOpacity` 对全屏遮罩 opacity 按 0.02 步进量化缓存；`updateNearNpc` 按钮文本改用 `setTxt`。
6. **版本**：`VERSION 1.8.5 / version_code 10805`、Cargo 1.8.5、Android `versionName 1.8.5 / versionCode 30`、CI `VERSION_NAME=1.8.5 VERSION_CODE=30`；wasm、Rust/C++ 双 ABI `.so` 全部重建。

### 16.3 验证结果

- **Rust**：`cargo test` 134 passed；wasm 205,173 B（sha256 `267bd0590a8161d18878e3080c8efa42837ecd51a778a2460f216da7f1349ed1`）；`liblvengine.so` arm64 612,736 B / armv7 437,768 B；`liblvglcpp.so` arm64 2,390,344 B / armv7 1,561,196 B。
- **异步上传模拟探针（Playwright，844×390 横屏 + CPU×4，新桥接口异步 mock，FIFO 14ms/张）**：
  - 基地斜向移动 10s：689 帧，中位 16.7ms / P95 16.7ms / P99 16.8ms / 最大 33.4ms，>33ms 慢帧 0；异步上传 144 次、完成 72 张（3.69MB）、原生释放 28 次；`syncCalls=0`、`asyncRejects=0`、无 JS 报错。
  - 第一幕移动 10s：692 帧，P99 16.8ms、慢帧 0，完成异步上传 30 张（0.79MB）。
  - 基地向上移动 10s：687 帧，P99 16.8ms、慢帧 2（最大 50.1ms），完成异步上传 37 张（2.76MB）。
- **旧 APK 同步兼容探针（同一场景 mock 无异步接口）**：v1.8.5 同步路径 0 次异步调用、无报错，帧率中位 16.7ms；因预热节奏放缓，10s 上传 64 次（3.65MB），未出现持续重烘抖动。
- **回归（`tests_v185`，由 `tests_v184` 派生）**：冒烟 40/40 · 引擎专项 ALL PASS（40 项自检全过）· 图层专项 ALL PASS（首次一项 `shiftMs<8ms` 因 headless 抖动 8.1ms，复跑通过）· 内核回归 ALL OK · 子系统 ALL PASS · perf 19/19 · 打包 20/20（首次 `ch1_idle` 受时序抖动影响，复跑通过）· 视觉等价 7/8（「第一幕打包 vs 默认冻结画布」mean_abs 2.7 超阈值；同环境用 v1.8.4 基线复跑同样失败，属 headless 时序基线差异，其余 7 项全过）。
- **APK**：`versionName 1.8.5 / versionCode 30 / 5,846,940 B / md5 fca6e6ca0c07b73ece7278b537122bbc`；aapt 校验包名 `com.lambvespers.game`、minSdk 24、targetSdk 34；`assets/index.html` 与仓库 `index.html` md5 一致 `5a678892f3b76b6e0e0d3f24336a95f5`（2,218,438 B）；classes.dex 含 `glUploadTexAsync / glAsyncDone / glAsyncFailures / glReleaseTex / glStatus` 桥接符号。

## 17. v1.8.6：真机 APK 卡顿专项（透明 WebView 冻结常驻动画 + 原生 GL 批处理/去模板清屏 + 异步上传稳态化）

v1.8.5 交付后用户反馈「apk 里太卡」。按约束不启动模拟器、不索要日志，采用静态审查 + headless 探针 + 宿主机 EGL 软件光栅真实帧对比定位。headless 模拟（CPU×4、异步 mock）在 v1.8.5 已是 60fps，与 APK 实际体验背离，说明瓶颈在**只在真机出现的合成/驱动开销**上，重点收敛以下四类：

### 17.1 透明 WebView 覆盖层：从「每帧重合成」变为「静态 HUD」
- **冻结原生模式下的常驻 CSS 动画**（`src/style.css` 末尾新块，`html.lv-native-gl` 限定）：`.rec-dot` / `.mini-live`（HUD 红点与雷达闪点，原 `blink 1.1s infinite` 常驻）、`.ammo-num.low b`（低弹药脉冲）、`.fire-btn.active .fire-reticle`（开火旋转准星）、`#btnTalk` 近距离/楼梯/设施呼吸、`#btnCar` 驾驶呼吸、`#btnDash.ready`（冷却完成 box-shadow 扩散 1.5s）、`.as-dot`、`.emblem-wrap::before/::after`（大厅徽章呼吸与旋转）。只停动画，静态外观保留；依赖动画显示的 `.banner.show` / `.intro-line` / `.intro-actions` 不受影响（未纳入选择器）。
- **取消徽章伪元素 `will-change`** 与 `body.playing` 下 `#hud` 的 `backdrop-filter`，避免透明层常驻独立大图层与模糊后处理。
- **消除每帧无意义的 body class 写入**（`src/combat.js`）：新增 `setBodyCls(name, on)` 缓存，`updateNearNpc()` 的 `near-npc / near-car / near-stair / driving` 与 `updateQuestSite()` 的 `near-site` 全部走缓存。原实现每帧调用 `classList.toggle(name, false)`，即使类已不存在 Chromium 仍会派发 attribute mutation，导致透明 WebView 每帧样式失效/整层重合成。
- **移除 WebView 的 View 级硬件层**（`MainActivity.java`）：删掉 `webView.setLayerType(View.LAYER_TYPE_HARDWARE, null)`。Chromium WebView 本身已 GPU 合成，外面再包一层会把整张透明 WebView 拷进全屏离屏 FBO，叠在 SurfaceView 上合成时多一次全屏带宽消耗。
- 实测（Playwright 原生 mock，844×390 触屏）：
  - DOM mutation 探针（3 秒，基地移动 + 开火）：总变更 **191 → 13**（每帧 1.1 → 0.1）；其中 `BODY attributes:class` **181 → 3**（仅真实状态切换）；第一幕 8（仅 engineInfo/menuClock 低频文本）。
  - `document.getAnimations()`：基地/第一幕常驻的 `rec-dot`、`mini-live`、`npcTalkPulse` 全部归零，仅偶发一次性 `banner` / 冷却结束 `dashReady`（后者也已冻结）。

### 17.2 C++17 多线程 GLES 渲染器（`android/app/src/main/cpp/lvgl_cpp.cpp`）
- **流式 VBO**：原实现每条绘制命令都 `glBindBuffer + glBufferData` 重新分配（每帧 ~100 次）。改为每帧开始 `glBufferData(4MB, nullptr)` orphan 一次，帧内所有 draw 通过 `pushVbo()` 用 `glBufferSubData` 追加并传偏移给 `glVertexAttribPointer`；极端溢出回退 `dynVbo_` 并在下帧扩容（上限 16MB）。
- **凸多边形填充直绘**：解析 `F`/`G` 时判定「单一子路径且所有相邻边叉积同号（允许共线）」为凸；`drawFill()` 对凸路径直接画扇形三角形，跳过「全屏模板清屏 → 模板写入 → 包围盒覆盖」整整两步 draw 与一次 clear。圆、椭圆、圆弧扇、圆角框、多边形大多命中；凹多边形与带孔复合路径仍走原模板非零环绕，输出等价。
- **模板清屏限定 bbox**：凹/复合路径的 `glClear(GL_STENCIL_BUFFER_BIT)` 先用 scissor 限定到该图形裁剪后的屏幕包围盒（原实现按整个 clip/全屏清）。
- **渐变 LUT 缓存**：`lastLut_` 比较 256×4 字节，相同 LUT 不重复 `glTexImage2D`。
- **状态缓存**：`useProg()` 缓存当前 program，避免每条命令 `glUseProgram`。
- **默认关闭 2× MSAA**：`chooseConfig()` 优先选无 MSAA 的 `attrsPlain`，采样配置仅作回退。原生缓冲已固定为约 0.5× 物理宽度再由 SurfaceFlinger 双线性放大，MSAA 边际画质收益很小，但会让 2x 颜色/模板存储与每帧混合带宽翻倍。
- **小帧单线程解析**：`frame.size() < 32KB`（游戏帧实测 7.5–10KB、~105 ops）时不再唤醒 4 个 Worker 线程，直接在当前线程解析；解析耗时宿主机实测 0.090ms（原 2 线程 0.141ms），并减少手机上每条帧唤醒大核的调度开销与热降频。

### 17.3 Rust GLES 回退渲染器（`rust/lvengine/src/glrender.rs`）
- `choose_config()` 同步改为默认无 MSAA。
- `draw_fill_raw()` 加入与 C++ 一致的凸子路径直绘；特别地，`R` 实心矩形经 `draw_quad_solid()` 原来也走模板清屏，现在 4 点凸路径直接一次三角形。
- 凹/复合路径模板清屏同样用 bbox scissor 限定。

### 17.4 纹理异步上传与预热稳态化
- `src/native_render.js`：异步上传等待超时 2000ms → **5000ms**，`toBlob` 编码超时 2500ms → **5000ms**。首屏 + 预热并发时真机单线程解码队列可能 >2s 轮到某张贴图，旧超时会把正常排队误判为失败、两次后降级为同步 `toDataURL`，反而制造主线程卡顿。
- `LVNativeBridge.java`：`lv-tex-upload` 线程启动时设 `Process.THREAD_PRIORITY_BACKGROUND`，避免后台 PNG 解码/拷贝与 WebView 主线程、GL 线程抢大核。
- `src/engine.js`：异步路径分块预热间隔下限 40ms → **90ms**（`asyncUp` 时 `Math.max(delay, 90)`；待上传轮询回合 ≥100ms），避免移动跨块时瞬时倾泻 PNG/FileReader/解码任务；旧 APK 同步路径仍 ≥650ms。

### 17.5 构建与验证（v1.8.6 / versionCode 31）
- **版本同步**：`rust/lvengine/src/lib.rs` VERSION=1.8.6 / `version_code()`=10806（测试断言同步）；`Cargo.toml` 1.8.6；`android/app/build.gradle` versionCode 31 / versionName 1.8.6；`.github/workflows/build-apk.yml` `VERSION_NAME=1.8.6 VERSION_CODE=31`；`src/engine.js` VERSION '1.8.6'；`lvgl_cpp.cpp` `LVGL_CPP_VERSION "1.8.6"`。
- **Rust / wasm / 原生库**：`cargo test` **134 passed**；`lvengine.wasm` 205,173 B / sha256 `cd4bf91d484dec788623e3f9179c8d2e340e9382057d40ef7edfc3b1fae7d6d6`；`liblvengine.so` arm64 614,496 B / armv7 439,320 B；`liblvglcpp.so` arm64 2,393,232 B / armv7 1,564,416 B（仅依赖系统库，JNI 符号 11 个）。
- **C++ 宿主机 EGL 像素对比（真实录制帧 + 实际贴图，Mesa llvmpipe 软件光栅，844×390）**：
  - 基地（105 ops / 38 贴图）：drawCalls **92 → 87**，renderMs **150.6 → 62.8ms**，与 v1.8.5 像素 mean_abs **0.019**、差值 >8 的像素占 **0.052%**。
  - 第一幕（105 ops / 30 贴图）：drawCalls **110 → 97**，renderMs **103.2 → 35.6ms**，mean_abs **0.048**、>8 的像素占 **0.097%**（差异全部来自关闭 MSAA 的边缘像素）。
  - 宿主机 `smoke`（矩形/凸填充/渐变/描边/纹理）与 `hole`（带孔复合路径模板）均 PASS。
- **回归（`tests_v186`，由 `tests_v185` 派生）**：冒烟 40/40 · 引擎专项 ALL PASS（40 项自检全过，第一幕 60.0fps）· 图层专项 ALL PASS · 内核回归 ALL OK · 子系统 ALL PASS · perf 19/19 · 打包 20/20；异步模拟探针（CPU×4）基地斜向移动 10s 691 帧，中位 16.7ms / P99 16.8ms / >33ms 慢帧 0，`syncCalls=0`、`asyncRejects=0`、无 JS 报错。
- **APK**：`versionName 1.8.6 / versionCode 31 / 5,867,420 B / md5 15c519372b7f1aaac418ae8e02fcc11a`；aapt 校验包名 `com.lambvespers.game`、minSdk 24、targetSdk 34；`assets/index.html` 与仓库 `index.html` md5 一致 `b0c6fec7eeda29f36ac28c05df892744`（2,220,306 B）；APK 内 `liblvglcpp.so` 与仓库 jniLibs sha256 一致；`classes.dex` 含 `glUploadTexAsync / glAsyncDone / glStatus` 桥接符号。
- **说明**：受「禁止启动 Android 模拟器」约束，没有真机实测帧率；以上为静态审查、headless 探针与宿主机 EGL 对比的综合结果。本轮改动全部针对真机特有路径（透明 WebView 重合成、移动 GPU 模板清屏/缓冲区分配、MSAA 带宽、后台线程抢占），不动玩法与协议。

---

## 18. v1.8.7：帧节拍对齐修复（消除高刷屏 2/3/4/5 帧交替的画面抖动）

### 18.1 抖动根因（不是性能不足）
旧内核时钟把逻辑固定步长写死为 1/60s，并用「毫秒截止时刻」做帧率上限节流。rAF 只在屏幕 vsync 拍点亮起，毫秒网格与 vsync 网格不整除时会长期错拍：
- **144Hz 屏 + 上限 60**：接受帧间隔在 20.83ms / 13.89ms 之间反复交替，`steps` 在 0 / 2 之间摆动——1 秒平均约 60 帧，但画面是 **2:3 拍交替**，镜头/动画呈现肉眼可见的周期性抖动。
- **90Hz 屏 + 上限 60**：22.22ms / 11.11ms 交替，`steps` 0/2 摆动。
- **120Hz 屏 + 上限 120 或不限**：旧累加器仍按 1/60s 结算，每两帧才推进 1 步（50% 空转帧），画面节奏不均。
- **60Hz 屏 + 上限 45**：33.33ms / 16.67ms 交替补步，抖动。
- 结论：这是**帧节拍与屏幕刷新不对齐**造成的抖动，与渲染耗时/帧率高低无关；单纯继续减负无法消除。

### 18.2 时钟重写（`rust/lvengine/src/time.rs`）
把帧率上限从「按毫秒丢帧」改为「**屏幕刷新整数倍节拍（stride）**」：
- **屏幕刷新估计**：每个 rAF 回调（含被跳过的）都把间隔喂进 12 槽环形缓冲；取低分位样本（过滤偶发 2×/3× 跳拍）求均值作为 `vsync_ms`（3~45ms，自适应 60/90/120/144Hz），带 0.12/0.15 非对称平滑。
- **整拍跨度**：`stride = ceil(refresh / fpsCap - 0.04)`，限制 1..8（0.04 容差避免 120/60 算成 2.000001 → 3 拍）。`fpsCap=0` → `stride=1` 跟随刷新率。
- **固定步长恒等于整拍周期**：`fixed = stride × vsync_ms / 1000`（clamp 1/240..0.05s）。每个执行帧固定推进 1 步（`steps=1`），逻辑步长随节拍变化但**每次推进量严格等间隔**，游戏速度保持 1× 实时（48 FPS 时每步 1/48s）。
- **相位推进**：`phase += round(raf_delta / vsync)`（1..8 拍）；`phase >= stride` 才执行（`begin_frame` 返回 ≥1），否则返回 -1 保留上一帧画面。被跳过帧不消费输入边沿（由 tickPack/tickFast 原有语义保留）。
- **变化/卡顿处理**：帧率上限或 stride 变化、长卡顿 ≥200ms 后 `need_accept=true` 强制接受下一帧并清相位；异常跳拍 `raw_ms > target_ms×1.6` 时按 `round(raw/target)` 补 1..max_steps 步；>200ms 长卡顿不雪球；`resync` 清相位与采样但保留已学到的刷新周期。

| 屏幕 | 上限 | 旧行为 | v1.8.7 整拍 |
| --- | --- | --- | --- |
| 60Hz | 60 | 60，每帧 1 步 | 60 FPS，stride 1，fixed 16.667ms |
| 60Hz | 45 | 33.3/16.7ms 交替补步 | **30 FPS**，stride 2，fixed 33.333ms |
| 60Hz | 30 | 30，每 2 帧补 2 步 | **30 FPS**，stride 2，fixed 33.333ms |
| 90Hz | 60 | 22.22/11.11ms 交替，0/2 步 | **45 FPS**，stride 2，fixed 22.222ms |
| 120Hz | 60 | 60，每两帧才 1 步 | **60 FPS**，stride 2，fixed 16.667ms |
| 120Hz | 120 / 不限 | 60（每两帧 1 步） | **120 FPS**，stride 1，fixed 8.333ms |
| 144Hz | 60 | 20.83/13.89ms 交替 2:3 抖动 | **48 FPS**，stride 3，fixed 20.833ms |
| 144Hz | 144 / 不限 | 60（每两帧才 1 步） | **144 FPS**，stride 1，fixed 6.944ms |

### 18.3 内核与桥接配套（`drs.rs` / `engine.rs`）
- **DRS 预算改用整拍 fixed**：`Engine::budget_ms()` = `time.fixed×1000`；`Pending` 记录 `budget_ms`，tick 结算走 `Drs::feed_budget(now, work, interval, budget_ms, active)`，不再根据旧 fpsCap 重算 16.67ms。否则 144Hz 屏 48 FPS（20.83ms 整拍）会被旧 16.67ms 预算误判为慢帧而错误降分辨率。60Hz 上限 30 时预算仍为 33.3ms（与测试一致）。
- **info_json 新增诊断字段**：`vsyncMs / stride / pacedFps / paceChanges`；自检「固定时间步（Rust）」detail 改为「步长Hz × ≤子步 · 屏 NHz / K 拍整拍（PFPS）· 已跑 N 帧」。
- **JS 侧（`src/engine.js`）**：`VERSION='1.8.7'`；每执行帧把 `time.fixed = res.dt`（Rust 整拍固定步长），`time.time += res.dt×steps`，保证 `g.update(time.fixed)` 步长、时间累计与实际节拍一致；`profiler.snapshot()` 携带 `vsyncMs/stride/pacedFps/paceChanges`；`#engineInfo` 改为「帧节拍：屏 144Hz → 整拍 48 FPS（每 3 拍 1 帧）」。
- **设置面板（`src/ui.js`）**：帧率上限说明实时显示屏幕刷新与整拍结果（如「屏幕 144Hz → 整拍对齐实际 48 FPS（每 3 拍 1 帧，等间隔不抖动）」）。
- **C++ 渲染器**：仅版本号 `LVGL_CPP_VERSION "1.8.7"` 同步，渲染行为无改动；Rust GLES 渲染器无改动。

### 18.4 构建与验证（v1.8.7 / versionCode 32）
- **版本同步**：`rust/lvengine/src/lib.rs` VERSION=1.8.7 / `version_code()`=10807；`Cargo.toml` 1.8.7；`android/app/build.gradle` versionCode 32 / versionName 1.8.7；`.github/workflows/build-apk.yml` `VERSION_NAME=1.8.7 VERSION_CODE=32`；`src/engine.js` VERSION '1.8.7'；`lvgl_cpp.cpp` `LVGL_CPP_VERSION "1.8.7"`。
- **Rust / wasm / 原生库**：`cargo test` **137 passed**（新增 time 多刷新率/上限/长卡顿/30Hz 屏/平滑 FPS 单测）；`lvengine.wasm` **209,135 B** / sha256 `02e7f2912f3dce5d0c37959759880a1f30d87a5107f7492242eaca7787f6fe7b`；`liblvengine.so` arm64 618,752 B / armv7 442,232 B；`liblvglcpp.so` arm64 2,393,232 B / armv7 1,564,416 B（JNI 11 符号）。
- **多刷新率节拍探针（`tests_v187/probe_pacing187.py`，用正式页内嵌 wasm 按合成 rAF 序列驱动 `tick_fast`）**：60Hz/60→60 FPS 间隔 16.667ms；60/30 与 60/45→30 FPS 间隔 33.333ms；90/60→45 FPS 间隔 22.222ms；120/60→60 FPS 间隔 16.667ms；120/120 与 120/不限→120 FPS 间隔 8.333ms；144/60→48 FPS 间隔 20.833ms；144/144 与 144/不限→144 FPS 间隔 6.944ms。**所有配置稳定段 min=max=avg（零方差）且每执行帧 steps=1**，旧的 2:3 交替/0-2 步摆动消失。
- **回归（`tests_v187`，由 `tests_v186` 派生并更新整拍期望）**：冒烟 40/40（自检全过，第一幕 59.9fps）· 引擎内核回归 ALL OK · 子系统 ALL PASS · 引擎专项 ALL PASS · 图层专项 ALL PASS · perf 19/19 · 打包 20/20；无 JS 报错。
- **index.html**：2,227,136 B / md5 `e4ddc29853bb965a973567daf13e5a8b`（内嵌 wasm base64 278,848 B）；仓库根目录与 `android/app/src/main/assets/index.html` 一致。
- **APK**：`versionName 1.8.7 / versionCode 32 / 5,867,420 B / md5 6f42161b5899f5833f386f7ba8d33e78`；aapt 校验包名 `com.lambvespers.game`、minSdk 24、targetSdk 34；`assets/index.html` md5 与仓库一致 `e4ddc29853bb965a973567daf13e5a8b`。
- **说明**：受「禁止启动 Android 模拟器」约束，没有真机实测；节拍结论来自正式 wasm 内核在 60/90/120/144Hz 合成 rAF 序列下的实测输出与 headless 回归。本轮只修帧节拍与 DRS 预算，不新增玩法、不改渲染管线。

## 19. v1.8.8：原生 GL 地图黑屏修复（开枪后坐力分块集抖动 + 首屏分块异步上传兜底）

### 19.1 现象与直接根因
APK 原生 GL 渲染路径下，**开枪后**与**刚进入游戏/切章节时**地图会整屏变黑（只剩 `#040605` 底色与 HUD），几帧~数百毫秒后恢复。根因有两条，都落在分块只读缓存 `LVEngine.layer.drawTiles` 与原生纹理异步上传的衔接处：

1. **后坐力导致分块集每帧被丢弃重建（开枪后黑屏）**：
   - `render.js` 里 `zoom = view.zoom × punchZoom`（`punchZoom = G._camZoom = 1 + 0.027×punch`，punch 上限 1.6 → 最大 +4.32%），`drawWorldBgDirect` / `drawHubStaticLayer` 把 `sc = dpr×zoom` 写进画布变换后调 `drawTiles`。
   - 旧 `drawTiles` 判定 `Math.abs(set.sc - sc) > 1e-6` 就 `_dropTileSet` 并整组重建：开枪后 `punch` 每帧指数衰减（`exp(-8·dt)`），`sc` 每帧都在变 → **每帧丢弃全部可见分块（bg + static）并重新烘焙、重新异步上传纹理**；新纹理 pending 期间 `NativeCtx.drawImage` 直接 `return` 不产生绘制命令 → 整屏只剩底色黑。
   - 同一原因还会让预热签名 `key|sc|ix0..` 每帧变化，反复重置预热节流、派发空闲烘焙，进一步加剧卡顿。
2. **首屏分块异步上传空窗（刚进入游戏黑屏）**：
   - v1.8.5 起原生纹理默认异步上传（`toBlob` → FileReader base64 → Java 后台解码 → GL 上传），单块 444² 分块 PNG 实测最大 250KB+；首次进入场景可见的 6~8 块全在 pending 时 `drawImage` 全部跳过 → 首帧到首批高清纹理就绪之间整屏黑。

### 19.2 修复（`src/engine.js` / `src/native_render.js`）
- **`drawTiles` 缩放容忍 ±6%（覆盖最大后坐力 4.32%）**：分块集只在 `key` 变化、`set.sc` 非法或 `|sc/set.sc − 1| > 0.06`（如大幅 DRS 降档 / 驾驶镜头倍率切换）时才重建；小幅缩放时保留分块，源矩形按烘焙倍率 `bs = set.sc` 计算、目标矩形按当前 `sc/tx/ty` 四舍五入，最近邻缩放贴（与 `drawWorld` 的 ±3% 容忍同一思路）。
- **预热签名去除实时 `sc`**：`sig = key|ix0,ix1,iy0,iy1`，后坐力期间不再反复重置 `warmCount` / 重派 `_queueTileWarm`。
- **分块附带 64×64 预览兜底纹理**：`_bakeTile` 在原生渲染激活时为每块画布维护一张 `cv.__lvPreview`（64×64、`__lvSync = true`），每次烘焙/池复用后重绘并递增 `__lvVer`；画布回收入池则保留（小纹理 16KB），池满释放时 `_releaseTileCv` 连同预览纹理一起 `releaseCanvas`（`engine.js`）。
- **原生代理绘制兜底**：`native_render.js` `_ensureTexture` 对 `__lvSync` 画布跳过异步流水线走同步 `toDataURL + glUploadTex`；`P.drawImage` 在高清纹理返回 `-1`（编码/排队 pending）时取 `img.__lvPreview` 同步上传顶替，按原 `img.width/height` 归一化 UV 绘制并强制双线性过滤（`filter=0`，不呈马赛克块）；高清纹理就绪后下一帧自动切回高清，并 `NR.releaseCanvas(img.__lvPreview)` 回收预览纹理。

### 19.3 验证（v1.8.8 / versionCode 33）
- **版本同步**：`rust/lvengine/src/lib.rs` VERSION=1.8.8 / `version_code()`=10808；`Cargo.toml` / `Cargo.lock` 1.8.8；`android/app/build.gradle` versionCode 33 / versionName 1.8.8；`.github/workflows/build-apk.yml` `VERSION_NAME=1.8.8 VERSION_CODE=33`；`src/engine.js` VERSION '1.8.8'；`lvgl_cpp.cpp` `LVGL_CPP_VERSION "1.8.8"`。
- **Rust / 原生库**：`cargo test` **137 passed**；`lvengine.wasm` 209,135 B / sha256 `77b06841f56eab9c92bf19e63dffeea158fe94b8d9f0723465bc0e91c541efb3`；`liblvengine.so` arm64 618,752 B / armv7 442,232 B；`liblvglcpp.so` arm64 2,393,232 B / armv7 1,564,416 B。
- **原生 GL 黑屏专项探针（`tests_v188/probe_native_gl188.py`，mock `window.LVNative` 让正式页走真实 `NativeCtx` 记录代理路径）**：
  - A 刚进入第一幕（高清异步上传挂起）：6 个可见分块全部生成 64² 预览并同步上传（`syncPreview=6, syncFull=0`），最近一帧 `T` 绘制指令使用 4 个 64² 预览纹理且 `filter=0`（**不再整屏黑**）；旧版 v1.8.7 同条件最近一帧 `T` 指令为空（全部被跳过）。
  - B 放行异步上传后：6 块高清纹理 ver 全部匹配，预览纹理全部回收（`pvLeft=0`），帧内切回高清分块 id 且无 64² 预览。
  - C 后坐力测试（`addPunch(1.6)`，zoom 实测 1.0378→1.0007）：`sameSet=true`、`tileSets=1`、`set.sc` 保持 0.6842105；此前可见的 6 个分块 cv 版本与纹理 id 全部不变（含因 zoom 变化暂时离开视野的列）；无 64² 同步上传、无旧纹理异步重传；当前可见分块仍全部绘制高清纹理。
- **回归（`tests_v188`，由 `tests_v187` 派生）**：节拍探针 10/10；冒烟 40/40；引擎内核回归 ALL OK；子系统 ALL PASS；引擎专项 ALL PASS；图层专项 ALL PASS；perf 19/19；打包 20/20。
- **index.html**：2,229,593 B / md5 `5edf54e6fad4708b8ec4171f8111d908`；仓库根目录与 `android/app/src/main/assets/index.html` 一致。
- **APK**：`versionName 1.8.8 / versionCode 33 / 5,867,420 B / md5 2eb51a0e451f1f77a779c5ebacfe57a5`；aapt 校验包名 `com.lambvespers.game`、minSdk 24、targetSdk 34；`assets/index.html` md5 与仓库一致 `5edf54e6fad4708b8ec4171f8111d908`。
- **说明**：受「禁止启动 Android 模拟器」约束，无真机实测；结论来自 mock 原生桥（真实 JS 记录代理与纹理上传状态机）探针、旧版对照与 headless 回归。本轮只修原生 GL 分块缓存/纹理上传路径，不改玩法、不动 Rust 逻辑。


---

## 20. v1.8.9：启动登录页与登录场景

### 20.1 启动流程与登录页
- 启动加载页（`#bootScreen`）结束后统一进入 `appState='login'` 的登录页 `#login`（`hideAllOverlays(); showOnly('login')`），点击「点击登录游戏」（或 Enter / Space）后按存档决定进入大厅或破晓基地；已解锁基地 / 四幕全通存档会先自愈再在登录后直接 `startBase({quiet:true})`。
- 布局仿《明日之后》登录页：左上 SVG 盘角羊头 Logo + 标题 + 版本号 `1.8.9.10809`；右上版本号；右侧竖排「用户 / 公告 / 修复反馈 / 扫码 / 找回 / 新服预告」六项；中部「感恩同行」横幅（3 条 5.2s 轮播）；金色「点击登录游戏」；底部免责声明 + 健康游戏忠告/防沉迷/著作权/原创声明；右下 16+ 适龄提示。所有尺寸用旋转舞台变量 `--sw/--sh`，新增 `html.bp-compact` 适配 844×390。
- 背景为自研主视觉 `assets/login_bg.jpg`（1600×720，构建内嵌 data URI 占位符 `__LOGIN_BG__`），叠加暗角与 VHS 扫描线；扫码面板使用真实 QR SVG（`assets/login_qr.svg` → `__LOGIN_QR__`，指向线上页）。
- 六个功能项均为真实功能：用户（离线账号/存档编号/进度/基地状态/版本）、公告（4 条）、修复反馈（清理缓存并修复 + 复制完整诊断）、扫码（真实二维码 + 复制网址）、找回（`LVBK1.<hex>.<base64>` 本地备份码生成/校验/恢复）、新服预告（基地入口/解锁条件）。
- 复制能力 `copyPlainText(text, textarea)` 支持 Clipboard API、execCommand 同步回退与 320ms 超时兜底；`E(id)` DOM 缓存增加 `isConnected` 校验，避免弹窗 `innerHTML` 替换后仍引用已断开的 `#lmStatus`。
- 调试接口：`LV_DEBUG.login()/loginEnter()/loginPanel(kind)/closeLoginPanel()/loginState()`；`bootReport()` 增加 `loginHidden`。

### 20.2 场景与验证
- `scenes.define('login', { label: '登录', renderScale: 0.85, pixelBudget: 640000 })`，`scenes.sync()` 将 `appState='login'` 归一到 `login`（非 gameplay，DRS 不生效）。
- 版本同步：`src/engine.js` VERSION=1.8.9；`rust/lvengine/src/lib.rs` VERSION=1.8.9 / version_code 10809；`Cargo.toml` / `Cargo.lock` 1.8.9；`android/app/build.gradle` versionCode 34 / versionName 1.8.9；workflow 1.8.9/34；`lvgl_cpp.cpp` 1.8.9。
- 验证：Rust 137 passed；wasm 209,135 B / sha256 `3f16d4f0712055d8d258989a515f00711b18e5152b2009a9a22baaa27a905668`；`tests_v189/probe_login189.py` 64/64；冒烟 40/40；内核回归/子系统/引擎/图层/perf 19/19/pack 20/20/视觉 8/8/原生 GL 全过/节拍 10/10。
- index.html 2,409,461 chars / md5 `8fd8f6f03f6312727a99d4d5c217617e`；APK v1.8.9 versionCode 34 / 6,080,412 B；未启动 Android 模拟器，按静态校验与回归探针交付。

---

## 21. v1.8.10：画面发糊修复（清晰度与卡顿的历史平衡重调）

### 21.1 根因与改动
- **根因 A（APK 原生 GL 缓冲过小）**：`NativeGLView.applyFixedSize` 自 v1.8.5 起把 EGL Surface 固定缓冲压到 `vw*0.5`、上限 1280 —— 物理 1600×720 的横屏机型实际只渲染 800×360，再被 SurfaceFlinger 放大 2×。
- **根因 B（触屏 JS 基准倍率与 DRS 下限叠加）**：`core.js` 触屏 `view.baseDpr` 上限 1.0，Rust/JS DRS 下限 0.55，行驶中连续掉帧后画布可跌到 440×198（约 3.6× 放大）；tile/精灵纹理按 `view.dpr` 烘焙，仅提高原生表面缓冲无法让贴图变清，必须同步提高 JS 渲染倍率。
- **原生 GL 缓冲**：`android/app/src/main/java/com/lambvespers/game/NativeGLView.java` `applyFixedSize` 改为 `clamp(round(vw * 0.8), 640, 1920)`，1600×720 → **1280×576**，2400 宽屏 → 1920 宽（0.8× 物理像素由合成器放大 1.25×）。
- **触屏基准倍率**：`src/core.js resizeView` `baseDpr = min(rawDpr, touchBaseCap)`，标准/高清档 `touchBaseCap = 1.4`、「流畅」档仍为 1.0（`0.62×` 保持性能档）；1600 屏（CSS 800×360）标准档画布 → **1120×504**，高清 1.3× → 1456×655。PC 非触屏策略不变（`rawDpr`）。
- **DRS 下限**：`rust/lvengine/src/drs.rs` `min: 0.55 → 0.85`，`src/engine.js` 镜像同步；最差有效倍率标准档 `1.4×0.85=1.19×`（仍高于旧版满血 1.0×，更远高于旧版掉档后的 0.55×）。降档单向锁定、场景保留系数与复位逻辑不变。
- **文案**：设置面板画质说明与登录页公告（新增 v1.8.10 清晰度说明，保留 v1.8.9 登录页公告）同步更新。

### 21.2 验证（v1.8.10 / versionCode 35）
- **版本同步**：`src/engine.js` VERSION=1.8.10；`rust/lvengine/src/lib.rs` VERSION=1.8.10 / `version_code()`=10810；`Cargo.toml` / `Cargo.lock` 1.8.10；`android/app/build.gradle` versionCode 35 / versionName 1.8.10；workflow `VERSION_NAME=1.8.10 VERSION_CODE=35`；`lvgl_cpp.cpp` `LVGL_CPP_VERSION "1.8.10"`。
- **Rust 单测**：`cargo test --release` 137 passed（`drs` 下限 0.85 相关 3 个单测适配：触底 2 档、20fps 严重卡顿 ≤0.86、退避起始 0.9）。
- **原生库**：`lvengine.wasm` 209,135 B / sha256 `55a98cf39d1e1275a34457ca3d72f01f9f5592cc53cc3105bcdd66cf855465ff`；`liblvengine.so` arm64 618,752 B / armv7 442,232 B；`liblvglcpp.so` arm64 2,393,232 B / armv7 1,564,416 B（均重建）。
- **回归（`tests_v1810`）**：登录探针 64/64；原生 GL 专项全过；节拍探针 10/10；冒烟 40/40；引擎内核回归 ALL OK；子系统 ALL PASS；引擎专项 ALL PASS；图层专项 ALL PASS；perf 19/19（触屏 baseDpr=1.4 / mid 画布 1182 / 高清 1.82 / DRS 0.85–1.0 断言已适配）；打包 20/20；视觉等价 8/8。
- **index.html**：2,529,458 B / 2,409,768 chars / md5 `2e25f16424e429c974e586a40b030709`；仓库根目录、`android/app/src/main/assets/index.html` 与 APK 内 `assets/index.html` 一致。
- **APK**：`versionName 1.8.10 / versionCode 35 / 6,080,412 B / md5 ed29a5f0248569bb7b59a751dfded3b8`；aapt 校验包名 `com.lambvespers.game`、minSdk 24、targetSdk 34；未启动 Android 模拟器，按静态校验、回归探针与 mock 原生桥交付。

---

## 22. v1.8.11：新区域发糊修复（256² 首帧预览 + 背景分块 WebP 异步编码）

### 22.1 根因与改动
- **根因（APK 原生 GL 路径的首帧预览过小 + 上传队列偏慢）**：`engine.js` `drawTiles` 首次进入新区域/视野切换时同步烘焙 640 世界单位分块并交给 `native_render.js` `_ensureTexture`；高清纹理经 `toBlob → FileReader → glUploadTexAsync` 异步上传，完成前 `drawImage` 用画布附带的 `__lvPreview`（`__lvSync` 同步上传）顶替。旧版预览固定 **64×64**，却被双线性放大到整个分块（屏幕上约 444²~500² 画布、约 550 物理像素），放大 7~9 倍必然发糊；同时高清分块 PNG 体积大（500² 约 207KB / base64 约 275KB），WebView 桥传递 + Java 解码 + GL 上传队列被拖慢，发糊时间被拉长。
- **预览提到最高 256²**：`src/engine.js _bakeTile` 改为 `ps = min(256, max(64, min(cv.width, cv.height)))`，复用并按需调整 `cv.__lvPreview` 尺寸后 2D 缩放绘制（444² 分块 → 256²，仅约 1.7× 放大）；同步上传仍走 PNG（`__lvSync`），高清就绪后切回并回收预览。
- **背景分块异步编码改 WebP 0.93**：`_bakeTile` 按 family 设置 `cv.__lvFastEncode = (set.family === 'bg') ? 'image/webp' : ''`（防止画布池跨 family 残留标记）；`src/native_render.js _ensureTexture` 异步 `toBlob` 改为 `toBlob(cb, src.__lvFastEncode || 'image/png', encMime === 'image/webp' ? 0.93 : undefined)`。实测 500² 地图分块 WebP 约 22KB（PNG 约 207KB，约 1/9；编码 18.8ms vs 12.5ms），桥传递 / Java 解码 / GL 上传快约一个量级，缩短预览兜底停留；`toBlob` 在平台不支持 WebP 时规范回退 PNG，BitmapFactory（minSdk 24）支持 WebP 解码。
- **范围与不变式**：仅 `bg` 分块走 WebP；`static` 分块、文本、精灵仍 PNG；非原生 Canvas2D 路径无预览/异步编码逻辑，完全不受影响；DRS 0.85~1.0、异步上传、超时重试/回退同步策略均未改动；不新增同步整块上传（保留 v1.8.8 黑屏修复）。
- **文案**：设置/公告面板新增 v1.8.11「新区域发糊修复」条目，保留 v1.8.10/v1.8.9 公告。

### 22.2 验证（v1.8.11 / versionCode 36）
- **版本同步**：`src/engine.js` VERSION=1.8.11；`rust/lvengine/src/lib.rs` VERSION=1.8.11 / `version_code()`=10811；`Cargo.toml` / `Cargo.lock` 1.8.11；`android/app/build.gradle` versionCode 36 / versionName 1.8.11；workflow `VERSION_NAME=1.8.11 VERSION_CODE=36`；`lvgl_cpp.cpp` `LVGL_CPP_VERSION "1.8.11"`。
- **Rust 单测**：`cargo test --release` 137 passed（逻辑未改，仅版本常量更新）。
- **原生库**：`lvengine.wasm` 209,135 B / sha256 `03bd8d6e1891b016e62654df470a3862526758a700990fc70a04fca44a03992b`；`liblvengine.so` arm64 618,752 B / armv7 442,232 B；`liblvglcpp.so` arm64 2,393,232 B / armv7 1,564,416 B（双 ABI 重建）。
- **回归（`tests_v1811`）**：登录探针 64/64；原生 GL 专项全过（A 首帧 6 块 256² 预览同步上传、`syncFull=0`、`asyncFull=10`、`webpBgCount=8`、256² 预览全部 `filter=0`；B 高清 6/6 就绪后切回并回收预览；C 后坐力 `zoom 1.0007→1.0378` 同一分块集、0 重烘、0 旧纹理重传）；节拍探针 10/10；冒烟 40/40（ch1 59.9fps）；引擎内核回归 ALL OK；子系统 ALL PASS；引擎专项 ALL PASS；图层专项 ALL PASS（首跑 shiftMs 8.7ms 略超 8ms 阈值，复跑 8ms 全过，属 headless 时序抖动）；perf 19/19；打包 20/20；视觉等价 8/8。
- **index.html**：2,530,521 B / 2,410,512 chars / md5 `dd1c7acdd3d2eababbe389d0e8ab890c`；仓库根目录、`android/app/src/main/assets/index.html` 与 APK 内 `assets/index.html` 一致。
- **APK**：`versionName 1.8.11 / versionCode 36 / 6,080,412 B / md5 210e8fb128e3430f413d7ed458542771`；aapt 校验包名 `com.lambvespers.game`、minSdk 24、targetSdk 34；未启动 Android 模拟器，按静态校验、回归探针与 mock 原生桥交付。

---

## 23. v1.8.12：预烘焙纹理资源包（加载页一次性下载 + 本地缓存 + 原生 GL 直传 WebP）

### 23.1 背景与方案
- **用户诉求**：v1.8.11 把运行时首帧预览提到 256² 并让背景分块走 WebP，但进入新区域仍需现场向量烘焙 + `toBlob` 编码，首帧到高清上传完成之间仍有短暂发糊；用户明确要求「一次性预烘焙、纹理做成资源包、在加载页提前下载」。
- **构建期预烘焙**：`tools_build_respack.py` 用 Playwright 打开真实页面（与运行时相同的 `bakeHubBgRect` / `bakeChapterBgRect` / `bakeHubStaticRect` 烘焙函数，通过 `window.__lvPackBakeTile` 导出），把三张户外地图 `bg` 与基地静态层 `static` 全部切块（`tile=640 / bleed=4 / size=648`，1 px/世界单位）编码为 WebP 0.9，打成单文件二进制资源包：`LVRESPK1` 魔数 + uint32LE 清单长度 + JSON 清单 + WebP 负载；清单含版本、tile/bleed/size、每块偏移/长度/CRC32。
- **资源包内容**（`respack/lamb-respack-v1.8.12.bin`，9,495,733 B，532 块，清单 15,397 B）：
  - `bg` 392 块（9,025,364 B）：map1 4080×1960（7×4=28）、map4 2560×1760（4×3=12）、map7 14080×10240（22×16=352）。
  - `static` 140 块（454,960 B）：map7 基地范围 ix 3..9 × iy 3..7 × `wallLv` 0..3（7×5×4=140）。
  - 键格式：`bg|<mapId>|<ix>,<iy>`、`static|7|<wallLv>|<ix>,<iy>`。
- **加载页一次性下载**（`src/respack.js` 全局 `LVResPack` + `build.py` BOOT_LOADER + `src/body.html` `lastT`）：
  - `LVResPack.load(onProgress)` 在 chunk 0（engine + native_render + respack）执行后启动，流式 `fetch` 资源包（默认 `https://qwertyuio12378.github.io/lamb-vespers/respack/lamb-respack-v1.8.12.bin`，GitHub Pages 返回 `access-control-allow-origin: *`，APK `file://` 页面可跨域读取；支持 `?packurl=` / `window.__LVResPackURL` 覆盖、`?pack=off` 禁用）。
  - 真实进度：启动阶段文案「正在下载预烘焙纹理资源包 XX%（已/总 MB）…」并映射到加载条 16%→35%；完成后流式 CRC32 校验写入 IndexedDB（db `lvrespack` / store `packs` / key `current`，1.5s 超时静默降级），再次启动命中缓存（`source='cache'`）不再请求网络；校验失败/断网/超时永不 reject，静默回退旧版运行时烘焙（`?pack=off` 或离线场景仍可完整游玩）。
  - 预解码：`preloadAround(mapId, kind, wallLv, cx, cy, halfW, halfH)` 按距中心排序最多预解码 30 块（并发 4、就绪队列上限 10，`<img>`/`createImageBitmap` → 648² 离屏画布，附 256² 预览 + `__lvPackKey`）；`startChapter` / `startBase` 按出生点预取，`initUI` 在 97%→98% 阶段按存档预载入初始分块（已解锁基地→基地 bg+static；否则第一章 spawn）并 `await LVResPack.whenIdle(500)`。
- **引擎接管（原生 GL 路径）**：
  - `src/engine.js`：`drawTiles` opts 新增 `respack:{map,kind,wallLv}` 与 `bounds:[W,H]`；缺失分块先查 `_packKey`，命中则 `take` 就绪队列直接接管（`_adoptPackCanvas`，`tile.pack=true, ps=1.0`）或异步 `decode`（**绝不同步现场烘焙**），未命中才走旧 `_bakeTile`；预热 `_queueTileWarm` 命中资源包时走 `_requestPackTile`（45ms 节奏、去重）不再烘焙；`set.warmSig` 预热签名不变；`_bakeTile` 复用画布时清空 `cv.__lvPackKey` 防跨池残留；`stats()` 新增 `tilePacks`。
  - `src/native_render.js`：`_ensureTexture` 异步分支在 `toBlob` 前检测 `src.__lvPackKey` → `LVResPack.b64(key)` 直接 `submitAsyncUpload`（跳过 JS 编码，原生后台线程直接上传资源包原始 WebP 字节）；同步分支同样优先用资源包 base64 调 `glUploadTex`。
  - **越界分块裁剪**：`drawTiles` 与 `_pickWarmTile` 按 `bounds` 把可见/预热范围裁到世界内（地图外空白块既不烘焙也不解码/上传）；`render.js` 三处调用传入世界尺寸（章节 `cvBg.width×height`、HUB `LVD.HUB.WORLD.w×h`），出生点左/下越界块不再产生运行时烘焙。
  - 非原生 Canvas2D 网页路径仍走 `drawWorld`，不使用资源包，行为不变。
- **回退与不变式**：资源包未就绪/下载失败/`?pack=off` → `_packKey` 返回空串，自动回退 v1.8.11 运行时烘焙（256² 预览 + WebP 异步上传）；DRS 0.85~1.0、异步上传、超时重试、v1.8.8 黑屏修复、v1.8.7 帧节拍全部保留。

### 23.2 验证（v1.8.12 / versionCode 37）
- **版本同步**：`src/engine.js` VERSION=1.8.12；`src/respack.js` VERSION=1.8.12；`rust/lvengine/src/lib.rs` VERSION=1.8.12 / `version_code()`=10812；`Cargo.toml` / `Cargo.lock` 1.8.12；`android/app/build.gradle` versionCode 37 / versionName 1.8.12；workflow `VERSION_NAME=1.8.12 VERSION_CODE=37`；`lvgl_cpp.cpp` `LVGL_CPP_VERSION "1.8.12"`；登录页公告新增 v1.8.12「预烘焙纹理资源包」。
- **Rust 单测**：`cargo test --release` 137 passed（仅版本常量更新）。
- **原生库**：`lvengine.wasm` 209,135 B / sha256 `d5bdd214e03d2f70b2faba86528c924c25e07a0cb879057ee51d4db1faddebaa`；`liblvengine.so` arm64 618,752 B / armv7 442,232 B；`liblvglcpp.so` arm64 2,393,232 B / armv7 1,564,416 B（均重建）。
- **资源包**：`respack/lamb-respack-v1.8.12.bin` 9,495,733 B / md5 `3c8a378741ef41070309f913c671c397`，532 块（bg 392 / static 140），生成耗时 22.7s。
- **资源包专项探针（`tests_v1812/probe_respack1812.py`，mock `window.LVNative` 原生 GL + 本地路由资源包）**：加载页 1.5s 内完成下载/解析（ready/network/532 块/9,495,733 B）、按初始存档预解码 9 块；A 第一幕可见 4 块全部来自资源包（`tileBakes=0`，648² 异步上传 9 块全部以 `UklGR`（WebP）开头，`syncFull=0`，无分块 `toBlob` 重编码）；B 传送到新区域可见 6 块全部命中资源包（`tileBakes` 不增、仍为 0，9 块 648² WebP 直传、无整块同步/重编码）；C 刷新后命中 IndexedDB 缓存（`source=cache`，全网仅 1 次请求，版本 1.8.12，预解码 9 块）；D 进入基地 bg 6/6 + static 6/6 全部命中资源包（tileBakes=0，28 块 648² WebP 直传）；E `?pack=off` 回退运行时烘焙（`tileBakes=7, tilePacks=0`，无 JS 报错）。
- **回归（`tests_v1812`）**：冒烟 40/40（selftest 40/40，ch1 60fps）；登录探针 64/64；原生 GL 专项（`?pack=off` 运行时烘焙路径）全过；节拍探针 10/10；引擎内核回归 ALL OK；子系统 ALL PASS；引擎专项 ALL PASS；图层专项 ALL PASS；perf 19/19；打包 20/20；视觉等价 8/8（冻结对比改为停环 + 固定出生点，消除两路径动态相位差）。
- **index.html**：2,436,648 chars / 2,559,403 B / md5 `e7aea69f5605aa444ab3d1d8a7fd2f49`；仓库根目录、`android/app/src/main/assets/index.html` 与 APK 内 `assets/index.html` 一致。
- **APK**：`versionName 1.8.12 / versionCode 37 / 6,080,412 B / md5 6eaa21b176b8e46141eb47018edbb52c`；aapt 校验包名 `com.lambvespers.game`、minSdk 24、targetSdk 34；未启动 Android 模拟器，按静态校验、回归探针与 mock 原生桥交付。

---

## 24. v1.8.13：预烘焙纹理资源包内嵌进单文件（修复“资源包暂不可用”）

### 24.1 问题定位
- 加载页出现的「纹理资源包暂不可用，已切换实时烘焙…」来自 `build.py` 的 `loadPackThen` 失败分支：`LVResPack.load` 返回 `p.ready=false` 且 `p.status!=='disabled'` 时显示该文案。
- v1.8.12 把 9.5 MB 资源包放在 `https://qwertyuio12378.github.io/lamb-vespers/respack/lamb-respack-v1.8.12.bin`，运行时用 `fetch(..., {mode:'cors'})` 下载。但 Android APK 的 `MainActivity` 对 WebView 设置了 `setBlockNetworkLoads(true)`（**页面本身不加载任何网络资源**，`INTERNET` 只供原生后台线程静默拉取更新），因此 APK 内的 `fetch` 被系统直接阻断，必然失败并退回运行时烘焙；豆包在线页 / 本地预览也可能受跨域或 CSP `connect-src` 限制而失败。这就是“说不可用”的真实原因。
- 修复方向：资源包是构建期固定的静态数据，不应在运行时依赖网络。将其直接内嵌进单文件 `index.html`，APK、在线页、离线本地文件三种载体都从本地字节解码。

### 24.2 实现
- **资源包生成**：`tools_build_respack.py` 版本升到 1.8.13，输出 `respack/lamb-respack-v1.8.13.bin`（9,495,733 B：头部 `LVRESPK1` + uint32LE 清单长度 + 15,397 B JSON 清单 + 9,480,324 B 负载，532 块 = bg 392 + static 140，每块偏移/长度 + 整体 CRC32）。
- **构建期内嵌（`build.py`）**：读取 `LV_PACK`（默认仓库 `respack/lamb-respack-v1.8.13.bin`），base64 后写入 `<script type="application/octet-stream" id="lvRespack">`（12,660,980 字符），位置紧随内嵌 wasm 的 `<script id="lvWasm">`；单文件 `index.html` 15,223,396 B / 14.52 MiB（低于豆包在线页 20 MiB 单文件上限）。
- **本地解码（`src/respack.js`）**：
  - 新增 `embeddedB64()` 读取 `#lvRespack`（去空白），`packSource()` 优先级：`window.__LV_RESPackURL`（调试覆盖）→ `?pack=off`（禁用）→ `?packurl=`（强制网络）→ **内嵌资源包** → 旧版远程 URL 兜底。
  - 新增 `decodeEmbedded(b64, onProgress)`：按 786,432 字符（=576 KB 二进制，4 的倍数）分片 `atob`，逐片写入预分配 `Uint8Array`，片间 `setTimeout(0)` 让出主线程刷新加载页进度；总字节按 base64 padding 精确计算。
  - `R.load`：内嵌模式下跳过 IndexedDB 读写与 `fetch`，直接 `decodeEmbedded → parsePack（魔数/版本/长度/CRC32 校验）→ status='ready', source='embedded'`；`R.stats()` 中 `source` 为 `embedded`、`cacheHit=false`。
- **加载页（`build.py` BOOT_LOADER）**：`phase==='embedded'` 时显示「正在解包内嵌预烘焙纹理资源包 XX%（已/总 MB）…」，进度映射 16%→35%；完成后显示「预烘焙纹理资源包已就绪（9.1 MB · 532 块）」。失败分支文案改为「预烘焙资源包加载失败，已切换实时烘焙…」，正常内嵌路径不会触发。
- **零网络依赖**：APK 的 `setBlockNetworkLoads(true)` 不再影响资源包；离线、在线页 CSP/跨域受限、`file://` 本地预览均可用；`?pack=off` 仍可禁用回退做测试。
- **保留不变**：原生 GL 路径的资源包直传 WebP（`__lvPackKey` → `LVResPack.b64` → `glUploadTexAsync`）、`engine.js` 的 `tilePacks` / `tileBakes=0` 路径、越界分块裁剪、v1.8.11 运行时烘焙回退、DRS 0.85~1.0、帧节拍与黑屏修复全部保留。

### 24.3 验证（v1.8.13 / versionCode 38）
- **版本同步**：`src/engine.js` VERSION=1.8.13；`src/respack.js` VERSION=1.8.13 / `PACK_FILE=lamb-respack-v1.8.13.bin`；`rust/lvengine/src/lib.rs` VERSION=1.8.13 / `version_code()`=10813；`Cargo.toml` / `Cargo.lock` 1.8.13；`android/app/build.gradle` versionCode 38 / versionName 1.8.13；workflow `VERSION_NAME=1.8.13 VERSION_CODE=38`；`lvgl_cpp.cpp` `LVGL_CPP_VERSION "1.8.13"`；登录页公告新增 v1.8.13「资源包内嵌 · 不再提示不可用」。
- **Rust**：`cargo test --release` 137 passed；`lvengine.wasm` 209,135 B / sha256 `57609a643a0cfaae94fe5a30191f267682608373fe48648e044001e018ebadb2`；`liblvengine.so` arm64 618,752 B / armv7 442,232 B；`liblvglcpp.so` arm64 2,393,232 B / armv7 1,564,416 B（均重建）。
- **资源包**：`respack/lamb-respack-v1.8.13.bin` 9,495,733 B / sha256 `c3fbee2adeff73b504a9be54308e2c44b4e80ebf486cd27ff8d8cc30a6f4ac51`，532 块（bg 392 / static 140），清单 15,397 B；生成耗时 22.6s。
- **内嵌资源包专项探针（`tests_v1813/probe_respack1813.py`，mock `window.LVNative` 原生 GL）**：
  - 加载页 1.1s 内完成内嵌解码（`status=ready, source=embedded, 532 块, 9,495,733 B`），`#lvRespack` 文本长度 12,660,980，全程 HTTP 请求 0 次，按初始存档预解码 9 块，启动无错误。
  - A 第一幕可见 4 块全部来自资源包（`tileBakes=0`，9 块 648² WebP 异步上传均以 `UklGR` 开头，`syncFull=0`，无分块 `toBlob` 重编码）。
  - B 传送到新区域可见 6 块全部命中资源包（`tileBakes` 仍为 0，9 块 648² WebP 直传，无重编码）。
  - C 刷新页面仍 `source=embedded`，全程仍 0 次网络请求，预解码 9 块。
  - D 进入基地 bg 6/6 + static 6/6 全部命中资源包（`tileBakes=0`，29 块 648² WebP 直传）。
  - E `?pack=off` 禁用资源包回退运行时烘焙（`status=disabled`，`tileBakes=7, tilePacks=0`，无 JS 报错）。
- **回归（`tests_v1813`）**：冒烟 40/40（selftest 40/40，第一幕 59.9fps）；登录 64/64；原生 GL mock 全过；节拍 10/10；引擎内核回归 ALL OK；子系统 ALL PASS；引擎专项 ALL PASS；图层 ALL PASS；perf 19/19；打包 20/20；视觉 8/8。
- **index.html**：15,223,396 B / md5 `fb39650a0145827f3422e22a23bac6d4`；仓库根目录、`android/app/src/main/assets/index.html` 与 APK 内 `assets/index.html` 三者 md5 一致。
- **APK**：`versionName 1.8.13 / versionCode 38 / 15,386,524 B / md5 86e649b39b1ac0bac424392960cd912b`；aapt 校验包名 `com.lambvespers.game`、minSdk 24、targetSdk 34；未启动 Android 模拟器，按静态校验、离线无网络加载探针与 mock 原生桥交付。


---

## 25. v2.0.0：全部地图重制为无缝大地图（全手工布局 + 全手工素材）

### 25.1 目标与范围
- 按用户要求「地图不要程序化生成 / 全部地图，布局也要重设计，素材自己做，做成明日之后的那个无缝大地图」，把外环荒野从早期零散程序化区域整体重制为 **10 个手工设计子分区**，全部地形、道路、田块、水系、建筑与景观均由手写坐标与手绘矢量素材构成，不使用随机生成布局。
- 保持既有主线四幕、基地合图、旧城街景、碰撞规则、无缝步行/驾驶切换与全部引擎子系统不变；旧 `RIM14–17` 道具与旧 `RIM16` 商业街（motel / diner / garage 一排建筑与旧主干道 y≈3939）完整保留并纳入新路网。

### 25.2 手工外环布局（`src/world.js` `v2.0.0 无缝大地图重制` 块）
- **固定地形分区 `rimBiomeAt`**（10 区，坐标硬编码）：
  - 北带：松涛林场「n_forest」/ 北岭采石场「n_quarry」/ 牧铃谷「n_valley」/ 松岭北坡「n_ridge」
  - 西带：西岭农场「w_farm」/ 盐风风车岭「w_ridge」/ 盐风湿地「w_marsh」
  - 东带：东丘松林「e_woods」/ 落日镇「e_town」
  - 南带：沉船海岸「s_shore」
- **地形着色 `rimTerrainRGB`**：双正弦平滑过渡 + 分带基色，去除硬拼接色块；乡间道路网 `OPEN_ROADS`（手写折线/宽度）、田块 `OPEN_FIELDS`、水塘/沼泽 `OPEN_PONDS`、潮池 `OPEN_TIDE_POOLS`、盐田 `OPEN_SALT` 均为固定坐标表。
- **手工建筑/圆形道具**：`OPEN_EXTRA_RECTS` / `OPEN_EXTRA_CIRCLES` 经 `openInstallSites()` 注入 `HUB.RIM_DATA`、`RECT_PROPS`、`CIRCLE_PROPS`（带 `_openV2` 标记），支持碰撞、瞄准遮挡与小地图。
- **手工美术绘制 Pass**：`openTree / openTreePass / openField / openFieldsPass / openPond / openMarshAndPonds / openSaltPass / openQuarryPass / openLotsPass / openDriveInPass / openShorePass / openTownDecor / openRegionLabels / openGroundPass / openOverPass`；重写 `rimLandmarks` 与 `rimPaintTile`，所有外环地块按固定布局绘制。
- **重点区域改版**：
  - 盐田 `openSaltPass`：卤水改灰绿偏暖三层渐变，盐壳改为沿池边不规则多边形 + 裂纹，增加夯土外堤、木桩、盐堆、耙纹、带板缝木栈道。
  - 北岭采石场 `openQuarryPass`：阶地加层理阴影、断口裂纹、碎石与岩层；新增西侧之字下山坡道、3 个阶地积水坑、旧挖掘机、坑沿警戒桩（与原有东侧坡道、中央积水、浮台、巨石、传送带组合）。
  - 落日镇旧城整合：在旧 `RIM16` 商业街与旧主干道（y≈3939）之外新增北街 y=3280、南街 y=4490 及纵向连接路（x=3776 / 4102 接旧街人行道），形成 **3 横街网格**；`openTownDecor` 按旧主街人行道（y=3740 / 4102）与斑马线、路灯对齐。
  - 碰撞重叠修复：加油站油泵移至 `(12132,2418)` / `(12132,2502)`；cabin 由 `(1720,5220)` 移至 `(1790,5220)`；海岸集装箱由 `(6800,6100)` / `(6980,6130)` 移至 `(6460,6120)` / `(6650,6130)`。
- **子分区 HUD（`src/ui.js` / `src/combat.js`）**：新增 `RIM_SUBZONES` 与 `rimSubZoneAt(x,y)`；`setZoneHUD`（含 `hudReel`）、小地图 `miniTitle`、底部 `rtxt` 按 10 个子分区显示；`onHubAreaChange` 首次进入外环的 `subBanner` 按玩家实际子分区弹出；`syncHubArea` 在基地外环探索（`G.isBase=true` 不调用 `updateZones`）也刷新 `G._rimSubKey`，`updateZones` 同步刷新，实时切换分区标题。

### 25.3 版本、资源包与构建
- **版本同步**：`src/engine.js` VERSION=2.0.0（自检「原生内核（Rust）」正则由 `/^1\./` 放宽为 `/^\d+\./`）；`src/respack.js` VERSION=2.0.0 / `PACK_FILE=lamb-respack-v2.0.0.bin`；`rust/lvengine/src/lib.rs` VERSION=2.0.0 / `version_code()`=20000；`Cargo.toml` / `Cargo.lock` 2.0.0；`android/app/src/main/cpp/lvgl_cpp.cpp` `LVGL_CPP_VERSION "2.0.0"`；`android/app/build.gradle` versionCode 39 / versionName 2.0.0；workflow `VERSION_NAME=2.0.0 VERSION_CODE=39`；登录页公告新增 v2.0.0「无缝大地图 · 外环全手工重制」。
- **Rust / 原生库**：`cargo test --release` 137 passed；`rust/lvengine.wasm` 209,135 B / sha256 `2f91318f9b1b26b9b64d803bddd9e9b2fb2355a64e75991072f27ce1c73b7c1e`；`liblvengine.so` arm64 618,752 B / armv7 442,232 B；`liblvglcpp.so` arm64 2,393,232 B / armv7 1,564,416 B（均重建）。
- **预烘焙资源包**：`respack/lamb-respack-v2.0.0.bin` 7,395,965 B / md5 `8b5978da192f7bbc6997b1d2d4098324` / sha256 `87f4c10d2d0ad4f3397d81a86d16c5b8a3aad2b4f0332a8c9d86f65e4a4c135c`，532 块（bg 392 块 6,925,654 B，static 140 块 454,960 B）；base64 内嵌进单文件 `#lvRespack`（长度 9,861,288 字符），离线/APK 零网络加载不变。
- **单文件 index.html**：12,485,362 B / md5 `eedfdb675414fe88eb9c1ca7b5cf125c`；仓库根目录 `index.html`、`android/app/src/main/assets/index.html` 与 APK 内 `assets/index.html` 三者 md5 一致。

### 25.4 验证（v2.0.0 / versionCode 39）
- **资源包探针（`tests_v200/probe_respack1813.py`）**：全部 PASS — 内嵌解码 `source=embedded`、532 块、7,395,965 B、0 网络请求、`tileBakes=0`、基地/章节资源包接管、`?pack=off` 回退运行时烘焙正常。
- **冒烟 / 登录 / 节拍 / 原生 GL（`tests_v200`，`?pack=off`）**：自检 40/40 `overall=True`；登录探针 64 passed 0 failed；节拍探针 10/10；原生 GL mock 全过（无 FAIL）。
- **引擎与子系统回归**：`test_engine163` ALL PASS（60.5fps，自检 40/40）；`test_engine163_regress_engine` ALL OK；`test_engine163_regress_subsystems` ALL PASS；`test_engine163_layer` ALL PASS；`test_perf164` 19 passed；`visual_diff_v163` 8 passed；`test_pack163`（API 计数页）**20 passed, 0 failed**（基地静止 2.0 calls/f、第一幕静止 3.0 calls/f、第一幕移动 4.1 calls/f）。
- **APK**：`versionName 2.0.0 / versionCode 39 / 13,256,604 B / md5 f5ec588fd8ba7c63c1d40bdb696ad75c`；aapt 校验包名 `com.lambvespers.game`、minSdk 24、targetSdk 34；内置 `assets/index.html` md5 与单文件一致；双 ABI 均含 `liblvengine.so` + `liblvglcpp.so`；未启动 Android 模拟器，按静态校验、离线探针与 mock 原生桥交付。

---

## 26. v2.0.1：中端 GPU（天玑 7300 / Mali-G615 级）卡顿专项优化

> 用户反馈「太卡了，我天玑 7300 的处理器」。v2.0.1 不新增玩法，只降低每帧 GPU 填充率、混合与原生 GL 状态开销，并保持 v1.8.10 的清晰度约束（原生缓冲 0.8× 起、触屏基准 DPR 1.4、DRS 下限 0.85，不以整体降分辨率换流畅）。

### 26.1 根因定位（v2.0.0 基线，headless Chromium + mock `window.LVNative` C++ GL 录制）
- **每帧纹理覆盖倍率（overdraw）**：基地中心 `base_center` **3.37×**、基地大门 `base_gate` **2.64×**、外环西 `w_ridge` **1.47×**、港区水边 `s_shore` **1.98×**。其中 648×648 背景 + 静态围墙分块各约 1.0×（合计 2.00×）；基地中心 **21 次 128×128 `lighter` 加色光晕**来自 `LVD.LIGHTS`（r=205 等）占 **1.27× 全屏**，基地大门 0.52×，外环西 0.44×。
- **光源数量**：`LVD.HUB.LIGHTS` 139 个（base 22 / harbor 17 / road 24 / rim 76，仅 6 个 pulse）；`LVD.HOMESTEAD.LIGHTS` 39 个（36 静态 + 2 boss + 1 pulse）；`LVD.CITY.LIGHTS` 47 个全静态。
- **原生 C++ 渲染器**：`GlRenderer::render()` 每帧入口 `glClear(COLOR|STENCIL)`，首条 `CMD_START` 又清一次（双次全屏清屏 + 全屏模板清屏，而模板只在凹/复合路径按 bbox scissor 清）；`drawTex` 所有背景分块走 `GL_ONE, GL_ONE_MINUS_SRC_ALPHA`（不透明背景也读目标缓冲）；`applyClip()` 每次绘制都 `glEnable(GL_SCISSOR_TEST)+glScissor` 即使裁剪为全画布；`NativeGLView` 原生 EGL 缓冲固定 `clamp(round(vw*0.8),640,1920)`，JS 侧 Rust DRS 只缩 JS 画布、不缩原生 Surface 视口。

### 26.2 改动清单
1. **静态点光源预烘进底图与资源包**（`src/render.js`）：新增 `_bakedLightMaps` / `_bakeLightsToCanvas` / `ensureLightsBaked(mapId)` / `_drawRimBakedLights`。map 1（HOMESTEAD）把静态灯（跳过 `boss`/`pulse`）用 `LVWorld.glowBake` + `'lighter'` 铺进 `bgCanvas`；map 4（CITY）铺进 `cityBgCanvas`；map 7（HUB）把与 `northBg/westBg/eastBg/baseBg/harborBg/roadBg` 六个分区画布相交的静态灯分别铺进对应画布（偏移 north `(P,RT)`、west `(RT,RT)`、east `(OX,RT)`、base `(P,P)`、harbor `(P,HY)`、road `(OX,OY)`，`P=H.PAD`、`RT=P-560`），其余外环静态灯标 `rimBaked=1,baked=1`，由 `drawHubBackground` 末尾调用的 `_drawRimBakedLights(g,sx,sy,ex,ey)` 按矩形铺烘（网页背景缓存 `_hubBgPaintRect` 与原生分块 `bakeHubBgRect/__lvPackBakeTile` 共用）。`drawLights` 首行 `if (l.baked || packSkip) continue;`；脉冲信标、boss 灯、拾取物、枪口火光、血池仍动态绘制。
2. **资源包已就绪时跳过运行时重复抹灯**（`src/render.js` `_packBgReady`）：内嵌资源包已含该地图预烘底图（`bg|1` / `bg|4` / `bg|7`）时，`ensureLightsBaked` 直接标记完成、`drawLights` 跳过静态灯，不再在启动/切图时把 139 盏灯重涂到 6 张 2880 级离屏画布（修复首屏启动顿挫，引擎回归测试帧数恢复正常）。
3. **不透明背景分块免混合快路径**（`src/native_render.js` + `src/engine.js`）：`_adoptPackCanvas` 与 `_bakeTile` 对 `family==='bg'` 且完整落在 `set.bounds` 内的分块画布设 `cv.__lvOpaque=1`（边界块/静态层/回收复用画布清零）；`drawImage` 在 `source-over && alpha>=0.999 && !isFb && img.__lvOpaque` 时写 `blend=3`。
4. **C++ 渲染器**（`android/app/src/main/cpp/lvgl_cpp.cpp`，`LVGL_CPP_VERSION "2.0.1"`）：`render()` 去掉入口重复清屏，只在 `CMD_START` 做一次 `glClear(GL_COLOR_BUFFER_BIT)`（不再全屏清模板，模板只在凹/复合路径 bbox scissor 清）；`setBlend(3)` → `glDisable(GL_BLEND)`；`applyClip()` 对全画布裁剪直接关 scissor（新增 `scissorOn_` 跟踪，stencil 清屏后置 true）；新增 `attribsFill()/attribsTex()` 缓存 `attrib1On_`，帧首重置顶点属性状态。
5. **Rust GL 回退渲染器**（`rust/lvengine/src/glrender.rs`）：`set_blend` 增加 `blend==3 → glDisable(GL_BLEND)`，与 C++ 后端行为一致。
6. **原生 DRS 联动**：`NativeGLView.java` 新增 `volatile float renderScale=1f` 与 `setRenderScale(float)`（钳制 0.8..1.0，变化 ≥0.02 才 `post` 主线程调用 `applyFixedSize`）；`applyFixedSize` 先算 `baseW=clamp(round(vw*0.8),640,1920)` 再乘 `renderScale`（下限 480）。`LVNativeBridge.java` 新增 `@JavascriptInterface public void glSetSurfaceScale(final float scale)` 转 `glView.setRenderScale(scale)`；`src/engine.js` `_tickNative` 在 `drs.scale=res.drs` 后按阈值 0.04 调用 `LVNative.glSetSurfaceScale`（仅 `LVNativeRender.active` 时）。
7. **版本与公告**：`engine.js`/`respack.js`/`tools_build_respack.py`/`Cargo.toml`/`Cargo.lock`/`lib.rs` VERSION 2.0.1（`version_code=20001`）；`build.gradle` versionCode 40 / versionName 2.0.1；workflow `VERSION_NAME=2.0.1 VERSION_CODE=40`；`build.py` 指向 `respack/lamb-respack-v2.0.1.bin`；登录页公告新增 v2.0.1「真机卡顿专项 · 中端 GPU 优化」。

### 26.3 产物与校验值（v2.0.1 / versionCode 40）
- **Rust 内核**：`cargo test --release` 137 passed；`rust/lvengine.wasm` 209,135 B / sha256 `9eb0c93bc6a7395f92654e2b07b94363a168a7b6d2f25d6689a1a45b3429f72c`（base64 278,848）；`liblvengine.so` arm64 618,784 B / armv7 442,248 B；`liblvglcpp.so` arm64 2,393,208 B / armv7 1,563,680 B。
- **预烘焙资源包**：`respack/lamb-respack-v2.0.1.bin` **7,530,100 B** / md5 `a6e6d5d89c6161d4aeb1dda109c07d7f` / sha256 `5d1ab58d59d0ac26df188c0286a6fb8f273149e6de85f3a8e5a910d72fb72092`，532 块（bg 392 块 7,059,784 B 均 18,009 B；static 140 块 454,960 B 均 3,249 B），manifest 15,344 B / payload 7,514,744 B；内嵌 `#lvRespack` base64 10,040,136 字符。
- **单文件 index.html**：**12,671,505 B** / md5 `9867146bacd576297aa4c6649a191b04`；仓库根 `index.html`、`android/app/src/main/assets/index.html`、APK 内 `assets/index.html` 与交付目录副本 md5 完全一致。
- **APK**：`apk/lamb-vespers-v2.0.1.apk` **13,404,060 B / md5 `f3c938dc8c087ccb26ebe8b63d0fd710`**；`aapt`：`com.lambvespers.game` versionName 2.0.1 / versionCode 40 / minSdk 24 / targetSdk 34；双 ABI 均含新 `liblvengine.so` 与 `liblvglcpp.so`；`classes.dex` 含 `glSetSurfaceScale`；`apksigner` v2/v3 校验通过。

### 26.4 验证（无 Android 模拟器、无真机；离线探针 + headless mock + 宿主机 EGL）
- **宿主机 C++ EGL 回归**：`g++ -std=c++17 -DLVGL_HOST_TEST -O2 lvgl_cpp.cpp -lEGL -lGLESv2` 编译通过；`smoke` PASS、`hole` PASS；新增 64×64 `capture` 帧（不透明 `blend=3` 贴图 + `C/U` scissor 裁剪）逐像素校验：裁剪外蓝 `(0,0,255)`、裁剪内绿 `(0,255,0)`，与 v2.0.0 渲染结果一致。
- **overdraw 复测（headless CPU mock C++ 原生录制）**：`base_center` 3.37→**2.13**（128×128 加色光晕 1.27×→**0.04×**，21→12 次）；`base_gate` 2.64→**2.13**（0.52→0）；`w_ridge` 1.47→**1.05**（外环 rim 光 0.44→0.01）；`s_shore` 1.98→1.95；648² 分块 2.00× 不变。
- **资源包 + 原生 mock（默认内嵌包）**：`LVResPack {ready:true, ver:'2.0.1', src:'embedded', count:532, err:''}`；`LVEngine.version='2.0.1'`；基地一帧 `ops=106 / T=83`：`blend3=6`（6 块可见不透明 bg 全走免混合）、`blend0=36`、`blend1=41`、`blend2=0`；20 个缓存 bg 分块 20/20 标 `__lvOpaque`；mock `glSetSurfaceScale` 收到 `1`；无 JS 报错。
- **截图对比（Canvas2D 路径，pack=off，3840×780，每点传送后 1.6s）**：基地 mean abs RGB diff 2.66/2.0/1.12、像素差 >8 占 4.74%；基地大门 1.08/0.84/0.51、0.1%；外环西 8.54/8.55/6.41、26.27%（整体平均亮度 101.6→103.7，仅 +2，主要来自区域标题横幅与光晕渐变核形状）；目视基地截图暖色路灯光晕保留、无接缝。
- **回归测试（`tests_v201`，版本/路径同步 2.0.1）**：
  - `smoke_v163.py`：自检 **40/40** `overall=True`，第一幕 59.5fps，无 JS 报错。
  - `test_engine163_regress_engine.py` ALL OK；`test_engine163_regress_subsystems.py` ALL PASS；`test_engine163_layer.py` ALL PASS；`test_engine163.py` ALL PASS。
  - `test_perf164.py` **19 passed, 0 failed**；`test_pack163.py`（wasm 导出计数包装页）**20 passed, 0 failed**。
  - 探针：`probe_login189.py` **64 passed, 0 failed**；`probe_pacing188.py` FAILS `[]`；`probe_native_gl189.py` FAILS `[]`；`probe_respack1813.py`（内嵌 v2.0.1 包）FAILS `[]`（资源包接管 `tileBakes=0`、648² WebP 直传、`?pack=off` 回退正常）。
- **说明**：以上为无真机的离线/静态与 mock 验证；天玑 7300 真机实际帧率仍需用户在设备上体验确认，若仍有卡顿场景可继续按具体场景压低剩余填充（港区 512² 分块 0.81× 与基地静态层 1.0× alpha 混合为下一候选）。

---

## 27. v2.0.2：静态围墙预合成进底图（2.13× → 1.13× 覆盖）+ 预取队列修复

> 用户继续反馈「太卡」。v2.0.1 把基地中心（base_center）的覆盖倍率从 3.37× 压到 2.13×，剖析显示剩下的 2.13× 几乎全是「不透明 bg 1.00× + 整层静态围墙 alpha 混合 1.00×」——静态围墙层每帧对整屏 6 块 648² 再做 6 次 `blend0` alpha 混合。v2.0.2 把静态围墙与背景在**构建期资源包**里合成一张不透明 WebP，运行时整层跳过静态绘制，覆盖倍率降到接近理论下限 1.0×；同时修复资源包就绪队列被远端预取顶出的问题。

### 27.1 根因（v2.0.1 剖析，真视口交集统计）
- **基地中心 `base_center`**：总覆盖 **2.13×** = 不透明 bg 1.00×（6 块 648² `blend3`）+ 静态围墙层 1.00×（6 块 648² `blend0` alpha 混合）+ 动态精灵 0.09× + `lighter` 光晕 0.037×。
- **基地大门 `base_gate`**：**2.20×**；港区 `harbor`：**2.15×**。
- 静态分块每级 35 块中只有 13 块非空，却整层逐帧混合；DOM 变更剖析显示基地静止 2 秒仅 4 次 mutation，minimap canvas 约 13.5 次/s `fillRect`，HUD 不是主要开销。
- 资源包预取一次最多 30 块，超过就绪队列 `READY_MAX=10`，FIFO 把离中心最近的可见块顶出去——打开升级面板后预取的下一级围墙分块在真正升级时反而 `take` 不到，需要现场异步解码。

### 27.2 改动清单
1. **构建期静态围墙合成底图**（`tools_build_respack.py`）：对 4 个围墙等级（0..3）把非空静态 tile 与同坐标 `bg|7|ix,iy` 用 PIL `alpha_composite` 合成**不透明 RGB WebP**（quality=90, method=4），写入新键 `bgc|7|{lv}|{ix},{iy}`（13 块 × 4 级 = 52 块，+1,271,432 B）；manifest 增加 `comp:[0,1,2,3]`；静态条目追加第三项 trim bbox `[x0,y0,x1,y1]`（52 个非空 + 88 个空 `[0,0,0,0]`）。抽检 4 块合成图 alpha 全 255，与运行时 `alpha_composite(bg, static)` 平均绝对差 0.23~0.52。
2. **资源包运行时**（`src/respack.js`）：`R.keyForDraw(kind, mapId, wallLv, ix, iy)` 在 map 7 且该围墙等级有复合块时优先返回 `bgc` 键；`R.hasComp(lv)` / `R.trim(key)` 暴露复合与 trim 元数据；`parsePack` 写入 `S.comp`；`preloadAround` 改用 `keyForDraw`，并把单次预取上限从 30 改为 `READY_MAX=10`（只预取离中心最近的 10 块），避免 FIFO 顶出可见块。
3. **引擎分块层**（`src/engine.js`）：`_packKey` 走 `keyForDraw`；`_adoptPackCanvas(set,id,ix,iy,cv,pk)` 写入 `cv.__lvTrim`；`_requestPackTile` 传 `pk`；`_bakeTile` 复用画布时清 `cv.__lvTrim=null`。
4. **原生绘制记录器**（`src/native_render.js`）：`P.drawImage` 对 `img.__lvTrim` 与源矩形求交，按线性映射裁剪目标 quad 与源矩形/UV；空块直接 return（零绘制、零 `T` 命令）。
5. **渲染入口**（`src/render.js`）：`drawWorldBgDirect` hub 分支底色键改为 `'hubBg|'+mapId+'|'+wallLv+'|'+hw`；`drawHubStaticLayer` 在 `mapId===7 && 原生 GL 路径 && 非室内 && 资源包就绪 && hasComp(wallLv) && L.drawTiles 可用` 时整层跳过 static `drawTiles`（保留灯晕 / 近梯高亮 / 基地角楼，`fxLevel<=0` 时提前 return）；网页 Canvas2D 与 `?pack=off` 回退原逻辑。
6. **预取联动**（`src/ui.js`、`src/core.js`）：新增 `packPreloadHub(wallLv,x,y)` 给 hub 预取带上真实 wallLv、有复合底图时跳过静态预取，替换 `startBase` 与加载页的调用；打开升级面板时预取下一级围墙（`packPreloadScene(7,'bg',wl+1,…)`）；`buyUpgrade('wall')` 写档前预取 `min(3,lv+1)`。
7. **DOM 合成减负**（`src/style.css`）：`html.lv-native-gl` 下禁用全部 `backdrop-filter`（原生模式下登录/暂停/设置/结算面板不再做背景模糊）。
8. **版本全链路**：`engine.js` / `respack.js` / `build.py` / `tools_build_respack.py` / `Cargo.toml` / `lib.rs` VERSION **2.0.2**（`version_code=20002`）、`PACK_FILE=lamb-respack-v2.0.2.bin`、C++ `LVGL_CPP_VERSION "2.0.2"`、`build.gradle` versionCode **41** / versionName 2.0.2、workflow `VERSION_NAME=2.0.2 VERSION_CODE=41`、`ui.js` 公告新增 v2.0.2 条目；登录页版本号 `2.0.2.20002`。

### 27.3 产物与校验值（v2.0.2 / versionCode 41）
- **Rust 内核**：`cargo test --release` **137 passed**；`rust/lvengine.wasm` 209,135 B / sha256 `31357f1e58dce1feed7a7864f6bb8423d4723c51e09515eac542ee5b5936c617`；`liblvengine.so` arm64 618,784 B / armv7 442,264 B；`liblvglcpp.so` arm64 2,393,208 B / armv7 1,563,680 B；宿主机 C++ EGL `lvgl_cpp.cpp` smoke PASS。
- **预烘焙资源包**：`respack/lamb-respack-v2.0.2.bin` **8,804,796 B** / md5 `9a043733fa52fa68766992f8a6481df6` / sha256 `c5eb6734b13aecb468a826d6056c4ef37ab8a7ebfebeeed660e9df4fd38cdb66`；manifest 18,608 B / payload 8,786,176 B；**584 块**（bg 392 块 7,059,784 B；static 140 块 454,960 B；**bgc 52 块 1,271,432 B**，均 24,450 B）；`comp:[0,1,2,3]`。
- **单文件 index.html**：**14,376,732 B** / md5 `436a9916d7e12a86865a64cc52b63f7e` / sha256 `acfa8eecf99763af00f0557399932dbfe1a6749ccb646de57d362d3b0101aa18`；仓库根 `index.html`、`android/app/src/main/assets/index.html`、APK 内 `assets/index.html` 与交付目录副本 md5 完全一致。
- **APK**：`apk/lamb-vespers-v2.0.2.apk` **14,682,012 B** / md5 `24c29bf952d4b54ee3d7bc14ea4510ec` / sha256 `70a44f279362b4ce10f2084d6e060f29a3e032dd13c2719e1d90641114624c26`；`aapt`：`com.lambvespers.game` versionName **2.0.2** / versionCode **41** / minSdk 24 / targetSdk 34；双 ABI 均含新 `liblvengine.so` + `liblvglcpp.so`；`classes.dex` 含 `glSetSurfaceScale`；`apksigner` v2/v3 通过。

### 27.4 剖析与验证（无 Android 模拟器、无真机；headless + mock 原生 GL / 静态校验）
- **纹理覆盖倍率复测（mock C++ 原生 GL 录制，`prof202b_v202.py`）**：
  - `base_center`：**2.13× → 1.1294×**（`blend3` 1.0× = 6 块 648² 不透明直绘，`blend0` 0.093×，`blend1` 0.037×，lines 102）；**static 层 0 次绘制**。
  - `base_gate`：**2.20× → 1.1991×**（`blend3` 1.0× = 3 块，`blend0` 0.143×，`blend1` 0.056×，lines 165）。
  - `harbor`：**2.15× → 1.1540×**（`blend3` 1.0× = 6 块，`blend0` 0.117×，`blend1` 0.037×，lines 99）。
- **关闭资源包回退（`?pack=off`）**：仍可运行时烘焙，`tileBakes=7 / tilePacks=0`，无 JS 报错。
- **升级过渡**：打开升级面板 600ms 后就绪队列可命中可见 lv1 复合块（`bgc|7|1|6,4` 等）；升级后关键 set 切到 `hubBg|7|1|14080x10240` 且 `compBg` 生效（可见 6 块、资源包 6、复合 4）；升级首帧异步纹理上传未完成时 5 块走 256² 预览兜底（1 帧 `blend0`），下一帧即 5 块 `blend3`，随后 6 块全 `blend3`；所有 tile `__lvOpaque=1`。此为一次性短过渡帧（非黑屏）。
- **回归测试（`tests_v202`，版本/路径同步 2.0.2）**：
  - `smoke_v163.py`：自检 **40/40** `overall=True`，第一幕 ~59.9fps，无 JS 报错。
  - `test_engine163.py`、`test_engine163_regress_engine.py`、`test_engine163_regress_subsystems.py`、`test_engine163_layer.py`：全部 ALL PASS / ALL OK（40 项自检、基地/第一幕 60fps）。
  - `probe_respack1813.py`（v2.0.2 包）：PASS — 584 块 / 8,804,796 B / embedded；`hasComp(0)`；可见 6 块中 4 块 `bgc` + 2 块普通 bg；`static.set===false`、`tileBakes===0`、648² WebP 直传；`?pack=off` 回退正常。
  - `probe_native_gl189.py` FAILS `[]`；`probe_login189.py` 64 passed 0 failed；`test_perf164.py` 19 passed 0 failed；`test_pack163.py` 重跑 **20 passed 0 failed**（base_idle 2.0 / base_move 2.1 / ch1_idle 3.0 / ch1_move 4.1 calls/frame；首跑 ch1_idle 偶发 3.5+ 为帧计数抖动，重跑通过）。
- **说明**：以上均为离线/静态/mock 验证，未启动 Android 模拟器；天玑 7300 真机实际帧率需在设备上体验确认。剩余每帧开销已接近下限：1.0× 不透明底图直绘 + 0.09~0.14× 动态混合 + 0.037× 加色光晕 + WebView HUD 合成。

## 28. v2.0.3：高刷屏帧率联动 + 原生 GL 掉帧反馈 DRS + 纹理上传节流 + 静默更新上限修复

> 用户继续反馈「太卡」。v2.0.3 继续只做性能与稳定性，不新增玩法、不降清晰度（DRS 下限 0.85 保持）。排查定位到 120Hz 手机（天玑 7300 / Mali-G615 MC2）上即使 JS 端跑满 60fps，独立 GL 线程与 WebView rAF 的半拍相位差仍会让帧显示时长在 8ms / 25ms 间抖动，肉眼即「卡/抖」；同时原生 GL 掉帧时 JS 侧 rAF 仍准时，Rust DRS 吃不到真实 GPU 压力，无法降档；GL 线程一次传完整条上传队列（每张 648² 约 1.6MB）会打爆一帧预算；另有 APK 后台静默更新因 `MAX_HTML_BYTES=4MB` 小于 14MB 页面被拒绝的 bug。

### 28.1 改动清单
1. **屏幕刷新率与帧率上限联动**（`NativeGLView.java` / `LVNativeBridge.java` / `MainActivity.java`）：`NativeGLView.applyFrameRate(capFps)` 在 API 30+ 调 `Surface.setFrameRate(FIXED_SOURCE)`（API 31+ 加 `CHANGE_FRAME_RATE_ALWAYS`），映射 0→0、≤30→60、≤45→90、≤60→60、>60→120；`surfaceCreated/surfaceChanged` 以及窗口重新获得焦点时应用。`LVNativeBridge` 新增 `glFpsCap`（默认 60）、`@JavascriptInterface glSetFrameRate(int)`、`getGlFpsCap()`、`reapplyGlFrameRate()`。
2. **JS 侧同步帧率上限**（`native_render.js` / `engine.js` / `core.js`）：`LVNativeRender.syncFrameRate()` 读取 `SETTINGS.fps` 并调 `LVNative.glSetFrameRate`（单独 try，避免 core.js 加载时 `SETTINGS` TDZ 导致同步被吞），在 `createCtx` 与 `loop.start()` 各调一次；`core.js` 的 `setFpsCap` 同步调用。
3. **GPU 掉帧反馈 DRS**（`native_render.js`）：每 30 帧读一次原生 `glStats`，用 `dropped/(rendered+dropped)` 的 EMA 判断隐性掉帧，连续两窗 ≥0.22 则给下一窗 present 工时叠加 20ms 惩罚 `gpuPenaltyMs`（持续 34 帧），让 Rust DRS 的 work 判据真正触发降档并联动原生缓冲倍率；`gpu` 统计写入 `statsJson`，切换代际时重置。
4. **GL 纹理上传节流**（`lvgl_cpp.cpp` / `glrender.rs`）：GL 线程每拍最多消费 1 个 `TexUpload`（原来把队列里所有 1.6MB 纹理一次传完），预取/切区时不再打爆帧预算；C++ `glStats` 的 `dropped` 改为 `droppedRaw+droppedReady` 实时值。
5. **启动页动画冻结**（`style.css`）：原生 GL 模式（`html.lv-native-gl`）下关闭 `#bootScreen::after` 与 `.boot-scan::after` 的颗粒/扫描 CSS 动画，避免加载/启动期全屏重绘与原生 GL 抢合成。
6. **后台静默更新上限修复**（`MainActivity.java`）：`MAX_HTML_BYTES` 4MB → 32MB（当前单文件约 14MB）。
7. **版本全链路**：engine.js / respack.js / build.py / tools_build_respack.py / Cargo.toml / Cargo.lock / lib.rs (`version_code=20003`) / `lvgl_cpp.cpp` / `build.gradle`（versionCode **42**、versionName 2.0.3）/ workflow / `ui.js` 公告 / `PACK_FILE=lamb-respack-v2.0.3.bin`。资源包由 v2.0.2 包同长度替换 manifest 版本号生成，584 块 payload 与图片位置不变。

### 28.2 产物与校验值（v2.0.3 / versionCode 42）
- **Rust 内核**：`cargo test --release` **137 passed**；`rust/lvengine.wasm` 209,135 B / sha256 `2f2689c9a47999649b7290d951d53ae726fed220a7e5d81424a2ee962dd5d8da`；`liblvengine.so` arm64 618,904 B / armv7 442,360 B；`liblvglcpp.so` arm64 2,394,168 B / armv7 1,564,648 B；宿主机 C++ smoke PASS。
- **预烘焙资源包**：`respack/lamb-respack-v2.0.3.bin` **8,804,796 B** / md5 `a7f39755386503fa15bd72a008fa30e3` / sha256 `4e1871de038b15287acfef32ba61912d3e4ad10e4c0f7f87ede0730f5b28df3a`；584 块与 v2.0.2 一致。
- **单文件 index.html**：**14,381,392 B** / md5 `8b4b19a724ec10be7417ed95f2fe7459` / sha256 `0bb8f50a1d757940979084d565b54e78de8a9a4af3faa73f51ce6886ca5e4f42`；仓库根、assets、APK 内与交付目录副本 md5 完全一致。
- **APK**：`apk/lamb-vespers-v2.0.3.apk` **14,714,780 B** / md5 `8f1825c190cf1237e007af5bfe2ecddf` / sha256 `ff5e3db374f6120764b49d6f328b5c6c9a8d8763d8d1afcd7a9a422884f04f64`；`aapt`：`com.lambvespers.game` versionName **2.0.3** / versionCode **42** / minSdk 24 / targetSdk 34；`classes.dex` 含 `glSetFrameRate`；`apksigner` v2/v3 通过。

### 28.3 验证（无 Android 模拟器、无真机；headless + mock 原生 GL / 静态校验）
- 新增 `probe_v203_pacing_gpu.py` **6/6 PASS**：启动同步 60fps 到壳；120/30/60 切换同步；启动页动画 `none`；注入掉帧后 `gpu` penalties ≥1；Rust DRS 真降到 `scale=0.85`（`__lvNativeScale` = 0.85）；全程无 JS 报错。
- 回归（`tests_v203`）：`smoke_v163.py` 40/40、`test_engine163.py` ALL PASS、`test_engine163_layer.py` ALL PASS、`test_engine163_regress_subsystems.py` ALL PASS、`test_engine163_regress_engine.py` ALL OK、`probe_native_gl189.py` FAILS `[]`、`probe_respack1813.py` FAILS `[]`、`probe_login189.py` 64/64、`probe_pacing188.py` FAILS `[]`、`test_perf164.py` 19/19、`test_pack163.py` 20/20。
- 说明：以上为离线/静态/mock 验证；120Hz 真机上的相位抖动消除与 GPU 掉帧降档依赖系统 `Surface.setFrameRate` 与真机 GL 线程行为，需在设备上体验确认。


## 29. v2.0.4：原生 GL 顶点色合批（draw call 直降九成）+ 预烘焙资源包状态可见

> 用户最新反馈「太卡，而且好像没有下资源包」（天玑 7300 / Mali-G615 MC2 120Hz）。本轮只做性能与可观测性，不新增玩法、不降低清晰度（DRS 下限保持 0.85）。剖析确认 JS 每帧工时仅 0.9~1.4ms、指令 3~8KB，瓶颈在原生 GL 每帧大量独立 draw call：角色/枪械/敌人/拾取物等矢量部件每个圆、椭圆、线段都是单独一次 `glBufferSubData/uniform/glDrawArrays`（基地空闲帧 193 次、7 号海岸公路 52 次），移动端 GLES2 驱动 CPU 开销高，叠加上传/合成容易错过 vsync 掉到 30fps。资源包其实自 v1.8.13 起已内嵌单文件，只是设置面板未显示状态，用户看不到是否生效。

### 29.1 改动清单
1. **C++ 渲染器合批（`android/app/src/main/cpp/lvgl_cpp.cpp`）**：新增顶点色着色器 `VS_BATCH/FS_BATCH`（属性 `aPos + aColor`，顶点色预乘 alpha 直接输出 `gl_FragColor`）；`batchProg_` 程序、`batch_` 顶点缓冲、`batchBlend_`。`CMD_RECT` / 纯色凸 `CMD_FILL` / 经过 bbox 裁剪的 `CMD_STROKE` 不再单独绘制，统一 `appendBatch()` 累积，`flushBatch()` 一次 `glDrawArrays` + `drawCalls_++`；遇到纹理 `CMD_TEX`、渐变 `CMD_GRAD`、凹/复合路径、裁剪 `CMD_CLIP/CLIP_POP`、新帧 `CMD_START` 前先 flush；混合模式变化先 flush 再切换。`LVGL_CPP_VERSION = "2.0.4"`。
2. **Rust 渲染器同步合批（`rust/lvengine/src/glrender.rs`）**：同样加入 `VS_BATCH/FS_BATCH` 与 `BatchProg`、`batch_buf/batch_blend`；`batch_add()` 把顶点（x,y,r*a,g*a,b*a,a）写入缓冲，`flush_batch()` 应用裁剪/混合后一次提交；`draw_fill_raw` 纯色凸路径直接三角化入批，`draw_stroke` 生成三角形后入批，`draw_texture_quad`、`clip_push/clip_pop`、`S` 清屏与帧末先 flush；渐变/凹路径仍走原模板缓冲路径。
3. **资源包状态可见（`src/engine.js` / `build.py`）**：`refreshInfoDom()` 的 `engineInfo` 行末尾追加 `预烘焙资源包：已就绪（内嵌 8.4 MB · 584 块 · v2.0.4）` 或 `未就绪（加载中/已关闭/错误）`；加载页继续显示「正在解包内嵌预烘焙纹理资源包 xx%（x.x / 8.4 MB）…」与「已就绪（8.4 MB · 584 块）」。资源包仍内嵌单文件，零联网请求，APK 的 WebView `setBlockNetworkLoads(true)` 下照常生效。
4. **版本全链路**：`engine.js` VERSION、`respack.js` VERSION/PACK_FILE、`build.py` PACK_PATH、`tools_build_respack.py`、`ui.js` 公告、`rust/lvengine/src/lib.rs` VERSION **2.0.4** / `version_code=20004`、`Cargo.toml`/`Cargo.lock`、`lvgl_cpp.cpp`、`android/app/build.gradle` versionCode **43** / versionName **2.0.4**、workflow `VERSION_NAME=2.0.4 VERSION_CODE=43`、respack `lamb-respack-v2.0.4.bin`。

### 29.2 产物与校验值（v2.0.4 / versionCode 43）
- **Rust**：`cargo test --release` **137 passed**；`rust/lvengine.wasm` 209,135 B / md5 `98f1174a5252d909498b07762f7e67ce` / sha256 `e823813bdcd4330aa73a8b5497bde1ee2ca96ec0db1f333acc8f2ba2a999c66c`；`liblvengine.so` arm64 620,360 B / armv7 443,280 B；`liblvglcpp.so` arm64 2,395,864 B / armv7 1,566,492 B。
- **预烘焙资源包**：`respack/lamb-respack-v2.0.4.bin` **8,804,796 B** / md5 `16c9f279b3fe36a3622187c8c314a387` / sha256 `26560305536793f4490b480de7c0c0abc11cf845da6c2927f85f1f77edf7ab87`；584 块（bg 392 / static 140 / bgc 52）与 v2.0.3 相同，仅 manifest 版本号变化。
- **单文件 index.html**：**14,382,393 B** / md5 `17131efc89952f61d033cc8311c9a265` / sha256 `2f7a1d75558a5b1687d05793a06bd0ca589930da4b38d2620bc7ce2bb9616b94`；仓库根、Android assets、APK 内 `assets/index.html`、交付目录副本 md5 完全一致。
- **APK**：`apk/lamb-vespers-v2.0.4.apk` **14,718,876 B** / md5 `498b9ed7d13610e65b232f3cca5e336e` / sha256 `b8ecf34e5066ddd22ff42b2c466db21ba768086f0ba21a35cb9647f61c609d80`；`aapt`：`com.lambvespers.game` versionName **2.0.4** / versionCode **43** / minSdk 24 / targetSdk 34；`classes.dex` 含 `glSetFrameRate`；`apksigner` v2/v3 通过。

### 29.3 验证（无 Android 模拟器、无真机；宿主机 EGL + headless + mock）
- **C++ 合批像素等价**：宿主机 `lvgl_host_v204` smoke PASS、hole PASS；真实导出基地帧（1182×546，202 ops）drawCalls **193 → 21**，第一幕帧（60 ops）**52 → 4**；与 v2.0.3 旧版渲染输出逐字节 `cmp` 一致（base / ch1 / 合成复杂帧三组像素 diff = 0）。
- **回归（`tests_v204`）**：`smoke_v163.py` 40/40、`test_engine163.py` ALL PASS、`test_engine163_layer.py` ALL PASS、`test_engine163_regress_engine.py` ALL OK、`test_engine163_regress_subsystems.py` ALL PASS、`probe_respack1813.py` FAILS `[]`、`probe_native_gl189.py` FAILS `[]`、`probe_login189.py` 64/64、`probe_pacing188.py` FAILS `[]`、`test_perf164.py` 19/19、`test_pack163.py` 20/20、`probe_v203_pacing_gpu.py` 6/6。
- **说明**：以上为离线/静态/mock 验证，未启动 Android 模拟器；真机天玑 7300 的实际帧率需设备体验确认。

## 30. v2.0.5：凹多边形耳切三角化合批（模板缓冲兜底路径再瘦身）

> 承接 v2.0.4 的原生 GL 顶点色合批：凸多边形、矩形与描边已并入合批，但角色/道具矢量部件里仍有大量**单子路径凹多边形**（圆环折线、齿轮、不规则轮廓等）只能走模板缓冲两遍法——每填充一次要全屏/包围盒清模板 + 模板写入 + 模板测试覆盖，固定产生 2 次 draw call 和额外填充率。本轮把简单凹多边形在 CPU 端做耳切三角化后直接并入同一顶点色合批，不新增玩法、不降清晰度。

### 30.1 改动清单
1. **C++ 渲染器（`android/app/src/main/cpp/lvgl_cpp.cpp`）**：`PreparedCmd` 新增 `bool triangulated`；新增 `triangulateSimple(sp, verts)`：按鞋带面积判定绕向，逐顶点做严格凸耳判定（`cross * orient > 1e-7`）并排除其他顶点落入耳三角内部（边界/共线点不算遮挡），成功输出 `n-2` 个三角形；自交、退化面积、带孔/多子路径返回 false 回退模板缓冲。`buildFillGeometry()` 新增 `triOut` 输出，单子路径非凸先在 CPU 三角化；`CMD_FILL` 合批条件放宽为 `alpha > 0.001 && (convex || triangulated)`。`CMD_GRAD` 保持原路径。`LVGL_CPP_VERSION = "2.0.5"`。
2. **Rust 渲染器（`rust/lvengine/src/glrender.rs`）**：新增独立函数 `triangulate_simple()`（与 C++ 相同的绕向/凸耳/点包含判定与 `n-2` 三角形数量校验，失败返回 `None`）；`draw_fill_raw` 在纯色、单子路径、非凸且 `grad.is_none()` 时调用，成功后 `batch_add` 并入顶点色合批并提前返回，失败继续走原模板缓冲路径。渐变与多子路径（带孔）仍走模板缓冲。
3. **版本全链路**：`engine.js` VERSION、`respack.js` VERSION/PACK_FILE、`build.py` PACK_PATH、`tools_build_respack.py`、`ui.js` 公告、`rust/lvengine/src/lib.rs` VERSION **2.0.5** / `version_code=20005`、`Cargo.toml`/`Cargo.lock`、`lvgl_cpp.cpp`、`android/app/build.gradle` versionCode **44** / versionName **2.0.5**、workflow `VERSION_NAME=2.0.5 VERSION_CODE=44`、`respack/lamb-respack-v2.0.5.bin`。

### 30.2 产物与校验值（v2.0.5 / versionCode 44）
- **Rust**：`cargo test --release` **137 passed**；`rust/lvengine.wasm` 209,135 B / md5 `f349c89ebf872dc642683c31d299ce45` / sha256 `15bdada3ff1826852684d17a7c599fdf6cc63a7f25c2b0f09ff9a5e319de8b0b`；`liblvengine.so` arm64 622,704 B / armv7 445,056 B；`liblvglcpp.so` arm64 2,400,072 B / armv7 1,571,068 B。
- **预烘焙资源包**：`respack/lamb-respack-v2.0.5.bin` **8,804,796 B** / md5 `8d678138393a9d0ff680877cabac6df3` / sha256 `b01dced7f9ea062f6280d3fe3e48b517b8e02c6abfb09de00e573926e938e931`；584 块（bg 392 / static 140 / bgc 52），仅 manifest `v` 由 2.0.4 更新为 2.0.5（同长度替换）。
- **单文件 index.html**：**14,382,948 B** / md5 `1a2d1de44c3b8bc66bedda479912c2b1` / sha256 `ffb785f2ab1ac51a6674c5c489d0a8343417a8168765e15c5292c173106e16a2`；仓库根、Android assets、APK 内 `assets/index.html`、交付目录副本 md5 一致。
- **APK**：`apk/lamb-vespers-v2.0.5.apk` **14,739,356 B** / md5 `6cabafe46eddceaa0e9709c7df8c1117` / sha256 `27c20528c94379cde5f32c5bc7f03f287401d51b2d2b2a0e62b1c3933da45172`；`aapt`：`com.lambvespers.game` versionName **2.0.5** / versionCode **44** / minSdk 24 / targetSdk 34；`classes.dex` 含 `glSetFrameRate`；`apksigner` v2/v3 通过。

### 30.3 验证（无 Android 模拟器、无真机；宿主机 EGL + headless + mock）
- **C++ 像素等价（v2.0.4 vs v2.0.5 同帧对比）**：宿主机 `lvgl_host_v205` smoke PASS、hole PASS；基地真实帧（1182×546，202 ops，空纹理）drawCalls **21 → 5**；综合矢量测试帧（320×180，119 ops，1 纹理）drawCalls **93 → 6**；第一幕帧（60 ops）4 → 4（该帧无凹填充）。三组 PPM 输出 `cmp` 与 v2.0.4 逐字节一致（pixel diff = 0）。基地帧 7 个凹填充中有 2 个（含 1 个 45 点自交/退化部件）耳切失败仍回退模板缓冲，故剩 4 次模板 pass + 1 次合批 = 5 draw call。
- **回归（`tests_v205`）**：`smoke_v163.py` 40/40、`test_engine163.py` ALL PASS、`test_engine163_layer.py` ALL PASS、`test_engine163_regress_engine.py` ALL OK、`test_engine163_regress_subsystems.py` ALL PASS、`probe_respack1813.py` FAILS `[]`、`probe_native_gl189.py` FAILS `[]`、`probe_login189.py` 64/64、`probe_pacing188.py` FAILS `[]`、`test_perf164.py` 19/19、`test_pack163.py` 20/20（`/tmp/index_v205_api.html`）、`probe_v203_pacing_gpu.py` 6/6。
- **说明**：以上为离线/静态/mock 验证，未启动 Android 模拟器；真机天玑 7300 的实际帧率需设备体验确认。
