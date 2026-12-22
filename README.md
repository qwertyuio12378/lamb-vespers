# 血羔晚祷 · LAMB VESPERS

复古邪典（cult）俯视角射击小游戏 —— 单文件 HTML5 游戏（自研引擎 **LVEngine** 驱动）+ 原生 Android 在线壳 APK。

- 🎮 **在线试玩（GitHub Pages）**：<https://qwertyuio12378.github.io/lamb-vespers/>
- 📱 **安卓 APK 下载**：[`apk/lamb-vespers-v1.5.0.apk`](apk/lamb-vespers-v1.5.0.apk)（约 1.5 MB，含 Rust 原生引擎 `liblvengine.so`，也可在 [Releases](../../releases) 页面下载）
- 🔗 **APK 直链**：<https://qwertyuio12378.github.io/lamb-vespers/apk/lamb-vespers-v1.5.0.apk>

![icon](android/design/icon-512.png)

## 游戏内容

- 第一章「黑水牧场」→ 第二章「圣乳工坊」→ 第三章「破晓渡口」→ 第四章「霓虹都会」，通关后进入「破晓基地」自由探索模式
- 变异的羊群各怀意识、行动不可预测；多形态精英羊 + 章节 Boss
- 手枪 / 霰弹 / 冲锋枪 / 步枪（含 95 式突击步枪）等多武器、自动换弹、武器列表与图标、食物补给、任务系统
- 破晓基地：围墙与墙顶步道、可升级设施、悬赏栏任务、驾驶汽车/船只；地图外环荒野（北岭采石场 / 盐风风车岭 / 落日镇 / 沉船海岸）+ 望潮大桥（桥下可通航，小船/渔船都能从桥底穿过，桥面会遮住船身）+ 望潮岛
- 设置：画质 / 帧率 / 自定义键位；辅助悬浮窗：无敌 / 无限子弹 / 直接下一段

## 自研引擎 LVEngine（`src/engine.js`，构建后内嵌于 `index.html` 顶部）

游戏主循环不再直接跑在 `requestAnimationFrame` 上，而是由 **LVEngine** 接管成帧：

> 📘 完整引擎技术文档（架构 / 模块 API / 双桥对照 / 构建测试 / 性能基线 / 版本记录）：[`docs/ENGINE.md`](docs/ENGINE.md)

| 子系统 | 说明 |
| --- | --- |
| Kernel | 模块注册表（`LVEngine.define/get`）、事件总线（`on/off/emit`，场景切换会广播 `scene:change`）、健康自检 `LVEngine.selftest()`、全局单例 `window.LVEngine`（v1.5.0）。`LVEngine.core` 标明内核：可用时恒为 `rust`（`LVEngine.nativeKind` = `jni` / `wasm` 标明载体），没有任何原生内核可用时是 `none`（引擎不启动，只显示提示层） |
| Time / Loop | 固定时间步 **1/60 s**（每帧最多 4 个逻辑子步（持续低帧、平滑帧间隔 > 28ms 时自适应降到最多 2 步，防「帧慢→多补 update→更慢」螺旋），追不上就丢弃积压防止螺旋卡顿）+ 引擎级帧率上限**截止时刻累加器**（45 / 120 这类非整除上限也能贴合平均帧率）+ 切后台回前台自动重同步时钟；逻辑、渲染、合成三阶段分别计时 |
| Scenes | 场景管理器：`attract`（大厅/序幕）、`chapter`、`base`、`road`、`interior`、`paused`、`boat`（晨星号离港）、`evac3d`（第一人称撤离）、`dead`、`over`，随游戏状态自动同步并触发 enter/exit 事件；**场景级内部分辨率 `renderScale` + 像素预算 `pixelBudget`**（大厅序幕：`renderScale 0.85` 且总像素预算 64 万，1440×900→0.70×、1920×1080→0.56×；切场景自动触发 `resizeView()` 并恢复） |
| DRS | **动态分辨率缩放**：只对游戏场景（`gameplay:true` 且游玩中）生效，每 30 帧结算一个窗口——JS 工时 > 预算×0.92，或帧间隔 > 预算×1.25，或窗口内掉帧（帧间隔 > 预算×1.25 的帧）≥ 3 帧时，内部分辨率 **-0.08**（冷却 900ms）；工时 < 预算×0.45 且帧间隔 < 预算×1.05 连续 2 个窗口时 **+0.04**（冷却 3500ms，且 15 秒内连续下调会让所需连续快窗口数翻倍：2→4→8…上限 480，防抖动）；范围 0.55×～1.0×，预算 = 1000 / min(帧率上限, 60)；切场景 / 复位后的头 12 帧为预热期（地图烘焙、后期层重烤）不参与结算；切场景 / 改画质 / 改帧率自动复位 1×；`LVEngine.drs.stats()` 可查当前系数与升降次数 |
| Renderer | 双后端合成器，`auto` 自动选择：**WebGL 后端**（`#lvStage` 整屏片元着色器：色散 / 扫描线 / 滚动亮带 / 动态胶片颗粒 / 划痕 / 暗角 / S 形调色 / 受伤红屏 / 酸液绿屏，`texSubImage2D` 纹理复用上传）；**Canvas2D 后端**（预烘焙离屏后期层按设备像素 1:1 直贴 + 双噪声帧交替，替掉原来 4 层 DOM `mix-blend-mode` 混合特效，检测到 SwiftShader 等软件渲染或 WebGL 不可用时自动选用）；撤离过场的“只留扫描线”后期由场景管理器 `scanOnly` 驱动 |
| Profiler | update / render / present 分阶段 EMA 耗时、FPS、当前场景缩放（`sceneScale`）；**帧时间遥测**（最近 180 帧环形缓冲：均值 / p95 / p99 / 1% low / 卡顿次数）；`LVEngine.profiler.overlay(true)` 或 `LV_DEBUG.engineOverlay()` 打开性能浮层；`LV_DEBUG.engine()` 查看快照 |
| Pool | 通用对象池（`acquire/release/stats`） |
| Cull（v1.3.6） | **视野裁剪管理器**：`drawWorld` 每帧 `LVEngine.cull.begin(camX, camY, vw, vh, 60)` 复用同一块 `vis` 矩形并清空计数；`inVis(x, y, m, vis)` 检测到引擎标记（`vis._c`）直接走 `cull.test()`，逐帧统计「测试 / 可见 / 裁掉」与累计裁剪率；外部自建 vis（大厅烘焙）没有标记 → 走原纯比较，语义不变。`info().cull` / 性能浮层 `裁剪 裁掉/测试` |
| Spatial（v1.3.6） | **均匀空间网格（碰撞宽相位）**：`LVEngine.spatial.Grid(cell, maxPad, w, h)` · `addBox/addCircle/cellAt/bucketsAround/stats`；`buildSolidGrid()` 由它登记 160px 网格（外扩 40px，与旧 `put()` 同款钳制），`solidStaticPad` 热路径与结果不变；`info().spatial` 给出格数 / 碰撞体数 / 登记槽数 / 单格最多 |
| Assets（v1.3.6） | **离屏画布登记**：`LVEngine.assets.track/untrack/clearGroup/stats`；外环地块缓存 `rim`、基地背景缓存 `bgCache` 统一登记、淘汰/重置时注销；`info().assets` 按组统计张数与估算内存（MB） |
| Storage（v1.3.7） | **存档服务**：`LVEngine.storage.save/load/remove/checksum/info`。存档写成信封 `{lv:1, sum:"<crc32 hex>", len, data}`，`sum` 由 Rust `hash.rs` 对 `data` 的 UTF-8 字节算 CRC32；读档逐字节复核——主槽损坏/解析失败自动回退备份槽 `key~bak`（上一次写入前的有效信封）并立刻自愈主槽；旧版裸 JSON 存档原样兼容（`source:"legacy"`），下次写入自动升级；`save` 只把能通过校验的主槽挪进备份槽；`LVEngine.storage.checksum("123456789") === 0xCBF43926`。游戏 `loadSave()/writeSave()` 已接入（`lamb_vespers_save_v1`），`info().storage` 给计数 |
| Query（v1.3.8） | **碰撞查询服务**：`LVEngine.query.load({cell,maxPad,w,h,walls,rects,circles}) / clear(x0,y0,x1,y1,pad,skipWalls) / ray(x0,y0,dx,dy,range,skipWalls) / stats() / ready()`。碰撞体（kind 0=墙 / 1=矩形 / 2=圆）登记进 Rust `query.rs` 的均匀网格宽相位（160px 格、外扩 40px），`clear` 判定「带半径 pad 的胶囊体沿线是否与障碍相交（圆角膨胀 rect⊕disk(pad)，带 12px 擦边放行）」，`ray` 返回最近命中点 `{hit,t,x,y,nx,ny,id}`；每次切图 `buildSolidGrid()` 自动 `uploadQueryWorld()` 上传当前地图碰撞体（第一幕 139 个 · 基地合图 529 个）；游戏 `pathClear / pathClearFor / hasLOS / hasLOSNoWalls` 改走 `query.clear`（`hasLOS` 再对动态闸门矩形做精确相交），`castPlayerRay` 改走 `query.ray`（弹着点精确到墙面）；`info().query`、浮层 `查询 N段/M束` |
| Nav（v1.4.0） | **导航流场（Rust `nav.rs`）**：`LVEngine.nav.build({cell,pad,w,h}) / ready() / flow(tx,ty,maxD) / dir(x,y) / blockedAt(cx,cy) / distAt(cx,cy) / focusX/Y() / dumpGrid() / dumpFlow() / stats()`。切图时 `buildNav()` 按当前世界尺寸烘焙 32px 格导航网格（pad 14px，格心精确碰撞判定；第一幕 128×62 格 / 基地合图 440×320 格），`computeFlow` 改为一次 `nav.flow` 调用（Rust 8 邻域 BFS、只复位上轮流过的格、`maxD` 有界搜索——基地合图用 56 格有界流场），`flowDir` 改为 `nav.dir`（3 步前瞻下坡 + 无更低格回退指向焦点）；`info().nav`、浮层 `流场 N次/M格`。**v1.5.0 增补 A* 网格寻路**：`nav.findPath(x0,y0,x1,y1,maxExpand)`（8 邻域正交 10 / 对角 14、octile 启发、二叉堆、禁切角、DDA 视线贪心拉直；目标格阻挡自动落到最近自由格中心；默认展开上限 120000，可调至 200000）→ `{ok,len,rawLen,steps,cost,expanded,start,goal,waypoints}`，失败带 `reason`（`bad_args / not_ready / start_blocked / goal_blocked / unreachable / max_expand`）；`nav.pathStats()` 累计寻路次数 / 最近路点数 / 原始格步数 / 展开数 |
| Camera（v1.4.0） | **2D 摄像机（Rust `camera.rs`）**：`LVEngine.camera.configure(vw,vh,w,h) / snap(x,y) / step(dt,tx,ty) / shake(v) / punch(v) / reset() / zoom() / stats()`。跟随 `k=1-e^(-6.5dt)`、边界钳制 `[vw/2, W-vw/2]`（视口大于世界时居中）、震屏 trauma（上限 1.8，偏移 `(rng×2-1)·trauma·15px`，衰减 `dt·(1.9+2.3·trauma)`，每次抽样走引擎随机源）、冲击缩放 punch（上限 1.6，`zoom=1+0.027·punch`，`e^(-8dt)` 衰减）；`updateCamera` 由引擎逐帧 `step` 回写 `cam.x/y`、`G.shake/punch/_camOx/_camOy/_camZoom/_camEngine`，`addShake/addPunch/shakeAtLeast/punchAtLeast` 同步进内核，传送等外部改坐标会被 `snap` 落位；`render()` 的震屏偏移与冲击缩放改读引擎输出；`info().camera` |
| Input（v1.4.0） | **输入映射（Rust `input.rs`）**：`LVEngine.input.bind(action,code,append) / unbind(action) / clearBindings() / keyDown(code) / keyUp(code) / clear() / endFrame() / down/pressed/released(action) / stick(x,y,dz,curve) / stats()`。最多 24 动作 × 32 键独占绑定（同键自动从其它动作移除）、按下/松开边沿在 `loop._tickNative` 每帧 `endFrame` 清除；摇杆整形（死区 0.16、曲线 1.25，屏幕 y 翻转成游戏 y）；游戏 `keydown/keyup/blur` 把真实按键送进内核，`keyActDown/actPressed/actReleased` 读内核，`setKeybind/resetKeybinds` 末尾 `syncKeybindsToEngine()` 全量同步（12 动作 / 13 键位），左摇杆 `bindStick.setFrom` 改走 `input.stick`；`info().input` |
| Anim（v1.5.0） | **补间动画 / 缓动（Rust `anim.rs`）**：`LVEngine.anim.eases / easeIndex(name) / ease(idOrName, t) / start({from,to,dur,ease,delay,yoyo,loop|loops,group}) / tick(dt) / value(id) / progress(id) / done(id) / cancel(id) / cancelGroup(g) / cancelAll() / active() / dump() / stats()`。Tween 池容量 512（已完结补间在下次 `start` 时回收），**14 种缓动**（linear, quadIn/Out/InOut, cubicIn/Out/InOut, quartOut, sineInOut, expoOut, backOut, elasticOut, bounceOut, circOut）；`delay` 期间保持 `from`；`yoyo` 往返连续（去程 `from→to`，回程 `to→from`，返程结束停在 `from`）；`loop:true` 无限、`loop:n` 共 n 趟、单帧跨多趟 overshoot 不丢进度（单帧最多 64 趟保护）；`cancel*` 立即回收；`stats()` 给 active/started/finished/cancelled/ticks/capacity/eases；`info().anim`、浮层 `补间 N` |
| Physics（v1.5.0） | **运动学圆体碰撞求解（Rust `physics.rs`）**：`LVEngine.physics.move(x,y,dx,dy,r,{maxStep,w,h,margin}) → {ok,x,y,hit,pushes,steps,dist}|null` / `overlap(x,y,r) → {hit,nx,ny,depth,id,kind}` / `stats()`。位移按 ≤ `maxStep`（默认 7px、最多 4096 子步）拆分防隧穿，每子步 2 遍顺序推出（与 `core.js resolveEntity` 同式同序：墙 → 矩形 → 圆），再按世界尺寸 `w×h` 与 `margin` 钳制（`w<=0` 或 `h<=0` 不钳制）；非法参数 / 碰撞世界未装载返回 `null`；`stats()` 给 calls/steps/pushes/clamps/overlaps/hitMoves/substep/passes；**游戏接入**：`combat.js` 闪避位移（820px/s × 0.17s）改由 `physics.move` 求解，动态规则（闸门/海岸/水域）仍由 JS 叠一层兜底；`info().physics`、浮层 `物理 M` |
| Rng（v1.3.6） | **引擎随机源外壳**：发生器本体在 Rust（`rng.rs` · SplitMix64，状态/种子/计数都在内核）；`LVEngine.rng.seed/next/range/int/chance/pick/stats`；启动用时钟播种，震屏抖动改用引擎随机源（无震屏时不抽随机数）；`info().rng`、浮层 `随机 N` |
| **Native（Rust 原生内核 · 唯一内核实现）** | 内核（固定时间步时钟 / 帧率上限节流 / DRS 动态分辨率状态机 / 帧时间遥测 pacing / Profiler 采样 / 场景上下文 / 随机源 / CRC32 / 碰撞查询）**只有一份 Rust 实现**（`rust/lvengine`），`engine.js` 里**不再有任何 JS 引擎实现/回退**：`drs.feed`、`time._sample`、`loop._tickJs`、`profiler.endFrame` 已全部删除。两种载体跑的是同一份 Rust 代码、同一个 JSON 协议：**Android APK** → `window.LVNative`（`LVNativeBridge` JNI）→ `liblvengine.so`；**浏览器 / 网页版** → `index.html` 里内嵌的 `<script id="lvWasm">`（`lvengine.wasm` 的 base64，同步 `new WebAssembly.Module/Instance` 实例化），接口与 JNI 桥同名同参。两者都不可用（WebAssembly 被禁用且无 `window.LVNative`，或原生内核运行中抛异常）→ `LVEngine.available=false` / `core=halted`：**不启动引擎、不出帧、不兜底**，全屏提示层 `#lvEngGate`（「LVENGINE · RUST CORE REQUIRED / 引擎内核未启动」）。JS 侧只剩渲染（Canvas2D / WebGL）、DOM、音频与逐帧调用原生 `tick()` 的薄胶水层 |

### Rust 原生内核（`rust/lvengine`，v1.5.0）

| 模块 | 说明 |
| --- | --- |
| `src/time.rs` | 固定时间步 1/60s（≤4 子步、50ms 钳制、累加器防雪球）+ 帧率上限截止时刻累加器（30/45/60/120 帧上限实测贴合）+ 平滑 FPS |
| `src/drs.rs` | 动态分辨率 DRS：30 帧窗口三判据（工时 0.92× / 间隔 1.25× / 掉帧 ≥3）→ -0.08（冷却 900ms）；快窗口连续 2 次 → +0.04（冷却 3500ms，连续降档时升级门槛 2→4→8…指数退避）；0.55×～1.0×；预热 12 帧；>150ms 异常间隔丢弃 |
| `src/pacing.rs` | 180 帧环形缓冲：avg / p95 / p99 / max / 1% low / hitch 次数与速率 / 平均工时 |
| `src/profiler.rs` | update / render / present / total 移动平均（k=0.08）与最近帧 steps |
| `src/scenes.rs` | 11 个场景表（boot / attract / chapter / base / road / interior / paused / boat / evac3d / dead / over），gameplay 标志决定 DRS 是否生效 |
| `src/engine.rs` | 每帧状态机：入口结算上一帧（profiler.endFrame → pacing.push → drs.feed）→ 节流 / 时钟 / 固定步数 → 返回 JSON；以及 `drs_stats_json / pacing_json / profiler_json / overlay_json / info_json / selftest_json` |
| `src/rng.rs` | 引擎随机源 SplitMix64（v1.3.6）：`seed_with / next_u64 / next_f64 / stats_json`，种子固定则序列完全可复现；0 / 非有限种子回退默认种子 |
| `src/hash.rs` | 内容校验 CRC32（IEEE，v1.3.7）：`crc32 / hex8 / Crc32Acc`（begin/update/finish 分段累计，供大字符串分块喂入）；标准向量 `123456789 → cbf43926`、`a → e8b7be43`、空串 → 0 |
| `src/query.rs` | 碰撞查询（v1.3.8）：`Collider{kind,id,x0,y0,x1,y1,r}` + `QueryWorld`（均匀网格宽相位、`stamps` 去重、`MAX_COLLIDERS 4096` / `MAX_CELLS 262144`、`pad>maxPad` 全量回退）；`segment_blocked` 精确线段-矩形 / 线段-圆（Liang–Barsky + 圆角膨胀 rect⊕disk(pad)，起点在膨胀区内按离开距离 ≤12px 擦边放行），`raycast` 最近命中（方向内部归一化，`t` 为像素距离，写 `last_hit` 法线/命中体 id）；`stats_json` 给出 colliders/cells/entries/segs/rays/blocked/hits/visited |
| `src/nav.rs` | 导航流场（v1.4.0）：`NavWorld`（cell/pad/w/h/cols/rows/blocked/neigh/dist/queue/vis/焦点与上次流场统计，`MAX_NAV_CELLS 524288`）；`build(&QueryWorld, cell, pad, w, h)` 逐碰撞体把外扩 pad 的包围盒覆盖到的格子按 `collider_hits_point` 精确判定（矩形 pad≤0 闭集、pad>0 欧氏距离 < pad，圆 dist < r+pad），非法参数返回 -1 并复位；`flow(tx,ty,max_d)` 8 邻域 BFS（只复位上轮访问格、`max_d<=0` 不限、阻挡目标用 5 格方形邻域取平方距最小自由格）；`dir(x,y)` 3 步前瞻下坡（无更低格回退指向焦点）；`blocked_at / dist_at / stats_json / dump_grid / dump_flow`；**v1.5.0**：`find_path(x0,y0,x1,y1,max_expand)`（A* + DDA 视线拉直 + 最近自由格回退 + `cost` 最优代价，`PATH_DEFAULT_MAX_EXPAND 120000` / `PATH_MAX_EXPAND_CAP 200000`）与 `path_stats_json` |
| `src/anim.rs` | 补间/缓动（v1.5.0）：`MAX_TWEENS 512`、`EASE_COUNT 14`、`LOOP_INF -1`、单帧最多 `MAX_LAP_STEPS 64` 趟；`ease_index / ease`（t 钳到 0..1、NaN→0、未知→linear）、`Tween{from,to,dur,delay,ease,yoyo,loops,t,wait,dir,loop_done,value,done}`、`AnimSystem{start, tick, value, progress, done, cancel, cancel_group, cancel_all, active, stats, stats_json, dump_json}`；`start` 前自动 prune 已完结补间 |
| `src/physics.rs` | 运动学圆体碰撞求解（v1.5.0）：`MAX_SUBSTEP_PX 7`、`MAX_SUBSTEPS 4096`、`RESOLVE_PASSES 2`；`rect_overlap / circle_overlap / overlap_deepest / resolve_pass / resolve_move`（返回 `MoveResult{ok,x,y,hit,pushes,steps,dist}`）+ `Physics{stats, move_circle, overlap, move_json, overlap_json, stats_json}`；测试辅助 `test_world(rects,circles,w,h)` |
| `src/camera.rs` | 2D 摄像机（v1.4.0）：`Camera::configure / snap / reset_fx / shake（min 1.8）/ punch_add（min 1.6）/ step(dt,tx,ty,&mut Rng)`；`FOLLOW_K 6.5`、`TRAUMA_MAX 1.8`、`PUNCH_MAX 1.6`、`SHAKE_PX 15`、`PUNCH_ZOOM 0.027`；`zoom() = 1 + punch·0.027`；非有限 dt/坐标安全；`state_json / stats_json` |
| `src/input.rs` | 输入映射（v1.4.0）：`InputState`（`MAX_ACTIONS 24` / `MAX_KEYS 32` / `DEFAULT_DZ 0.16` / `DEFAULT_CURVE 1.25`）；`bind`（独占迁移、append 语义）/`unbind_action`/`key_down`（重复按下不产生边沿）/`key_up`（未绑定键释放槽位）/`end_frame`（清边沿）/`down/pressed/released`/`stick(x,y,dz,curve)`（死区 + 幂曲线 + y 翻转 + 钳到单位圆，非法回退默认）；`stats_json` |
| `src/jni_api.rs` | 79 个 `Java_com_lambvespers_game_LVNativeBridge_native*` JNI 导出（只依赖 std + `jni` crate；v1.3.6 新增 `nativeRngSeed / nativeRngNext / nativeRngStats`，v1.3.7 新增 `nativeCrc32`，v1.3.8 新增 `nativeColBegin / nativeColAddBox / nativeColAddCircle / nativeColEnd / nativeQueryClear / nativeQueryRay / nativeHitT / nativeHitNx / nativeHitNy / nativeHitId / nativeQueryStats` 11 个，v1.4.0 新增 33 个：`nativeNavBuild / NavFlow / NavDir / NavDirX / NavDirY / NavBlockedAt / NavDistAt / NavStats / NavFocusX / NavFocusY`、`nativeCamConfigure / CamSnap / CamReset / CamShake / CamPunch / CamStep / CamStats / CamZoom`、`nativeInputBind / InputUnbind / InputKeyDown / InputKeyUp / InputClear / InputEndFrame / InputDown / InputPressed / InputReleased / InputClearBindings / InputStick / InputStickX / InputStickY / InputStickLen / InputStats`，**v1.5.0 新增 17 个**：`nativeAnimEase / AnimStart / AnimTick / AnimValue / AnimProgress / AnimDone / AnimCancel / AnimCancelGroup / AnimCancelAll / AnimActive / AnimDump / AnimStats`、`nativePhysMove / PhysOverlap / PhysStats`、`nativeNavFindPath / NavPathStats`） |
| `src/wasm_api.rs` | `wasm32-unknown-unknown` 的 C ABI 导出（`lv_call(op,a,b,c,d,e)` + `lv_out_ptr/lv_out_len`；v1.3.7 增加 JS→Rust 的 64 KiB 输入缓冲 `lv_in_ptr/lv_in_cap` 、分段 CRC 导出 `lv_crc_begin/lv_crc_update/lv_crc_end` 与 v1.3.8 的碰撞查询导出 `lv_col_begin/lv_col_box/lv_col_circle/lv_col_end/lv_query_clear/lv_query_ray/lv_hit_t/lv_hit_nx/lv_hit_ny/lv_hit_id`（op 17 = queryStats），以及 v1.4.0 的 31 个新导出：`lv_nav_build/lv_nav_flow/lv_nav_dir/lv_nav_dir_x/lv_nav_dir_y/lv_nav_blocked_at/lv_nav_dist_at/lv_nav_stats/lv_nav_focus_x/lv_nav_focus_y/lv_nav_dump_grid/lv_nav_dump_flow`、`lv_cam_configure/lv_cam_snap/lv_cam_reset/lv_cam_shake/lv_cam_punch/lv_cam_step/lv_cam_stats/lv_cam_zoom`、`lv_input_bind/lv_input_unbind/lv_input_key_down/lv_input_key_up/lv_input_clear/lv_input_end_frame/lv_input_down/lv_input_pressed/lv_input_released/lv_input_clear_bindings/lv_input_stick/lv_stick_x/lv_stick_y/lv_stick_len/lv_input_stats`（另 `lv_call` op 18/19/20 = navStats/camStats/inputStats），以及 **v1.5.0 的 17 个新导出**：`lv_anim_ease/lv_anim_start/lv_anim_tick/lv_anim_value/lv_anim_progress/lv_anim_done/lv_anim_cancel/lv_anim_cancel_group/lv_anim_cancel_all/lv_anim_active/lv_anim_dump/lv_anim_stats`、`lv_phys_move/lv_phys_overlap/lv_phys_stats`、`lv_nav_find_path/lv_nav_path_stats`（另 `lv_call` op 21/22/23 = animStats/physStats/pathStats））：`rust/build_wasm.sh` 用它构建 `rust/lvengine.wasm`（170738 B，v1.5.0），**内嵌进 `index.html` 当网页版的内核**（同一份 Rust 代码、同一套 op 编号/JSON 协议），Playwright 也用它冒充 `window.LVNative` 做 JNI 路径联调 |

- JNI 桥：`android/app/src/main/java/com/lambvespers/game/LVNativeBridge.java`（`@JavascriptInterface`：`ok/version/init/resync/setRunning/setScene/setDrs/drsReset/tick/drsStats/pacing/profiler/overlay/selftest/info/rngSeed/rngNext/rngStats/crc32/colBegin/colAddBox/colAddCircle/colEnd/queryClear/queryRay/hitT/hitNx/hitNy/hitId/queryStats` + v1.4.0 的 `navBuild/navFlow/navDir/navDirX/navDirY/navBlockedAt/navDistAt/navStats/navFocusX/navFocusY/camConfigure/camSnap/camReset/camShake/camPunch/camStep/camStats/camZoom/inputBind/inputUnbind/inputKeyDown/inputKeyUp/inputClear/inputEndFrame/inputDown/inputPressed/inputReleased/inputClearBindings/inputStick/stickX/stickY/stickLen/inputStats`，共 63 个 + v1.5.0 的 17 个：`animEase/animStart/animTick/animValue/animProgress/animDone/animCancel/animCancelGroup/animCancelAll/animActive/animDump/animStats/physMove/physOverlap/physStats/navFindPath/navPathStats`，共 82 个），`MainActivity` 在 `loadUrl` 之前 `addJavascriptInterface(new LVNativeBridge(), "LVNative")`
- 产物：`jniLibs/arm64-v8a/liblvengine.so`（456040 B）、`jniLibs/armeabi-v7a/liblvengine.so`（325612 B），仅依赖 `libc.so / libdl.so`，`-Wl,-z,max-page-size=16384`（16 KB 页对齐）；另有 `rust/lvengine.wasm`（`bash rust/build_wasm.sh` 生成，170738 B，base64 227652 字符内嵌 `index.html`，APK 与网页用同一份）
- `info()` 的 `native` 字段：`{ kind: jni|wasm, version: 1.5.0, abi, lib: liblvengine.so|lvengine.wasm }`（内核 JSON `info_json` 自报 `kind/lib/abi`）
- 设置面板「引擎信息」显示 `原生内核：Rust liblvengine.so v1.5.0`（APK）/ `原生内核：Rust lvengine.wasm（内嵌） v1.5.0`（网页）；性能浮层前缀 `Rust核` 并追加 `补间 N · 物理 M`；`LVEngine.selftest()` 共 33 项，其中 15 项来自原生侧（固定时间步（Rust）/ 动态分辨率（Rust）/ 主循环运行中（Rust）/ 帧时间遥测（Rust）/ 剖析器采样（Rust）/ 随机数发生器（Rust）/ 内容校验（Rust）/ 碰撞查询（Rust）/ 导航流场（Rust）/ 摄像机跟随（Rust）/ 输入映射（Rust）/ 补间动画（Rust）/ 碰撞求解（Rust）/ 网格寻路（Rust）/ 原生内核（Rust）），另有「视野裁剪（引擎）」「空间网格（引擎）」「资源缓存（引擎）」「随机源已接通（引擎）」「存档校验（引擎）」「碰撞查询（引擎）」「导航流场（引擎）」「摄像机跟随（引擎）」「输入映射（引擎）」「补间动画（引擎）」「碰撞求解（引擎）」「网格寻路（引擎）」12 项引擎子系统检查
- **v1.3.2 渲染后端策略**：`chooseBackend()` 的 `auto` 判定顺序 = 软件 GL → 2D；有 `lvAuto2d` 学习记忆 → 2D；触屏/移动设备 → 2D；否则 WebGL。看门狗 `renderer.autoWatch = { win: 50, fpsMin: 40, slowNeed: 2, ... }`（仅在 `preferred='auto'` 且当前 WebGL 时工作；触发后 `renderer.autoFallback2d()` → teardown + 2D 重建 + `drs.reset()` + 写 `lvAuto2d=1` + 广播 `renderer:backend{backend:'canvas2d', mode:'auto', auto2d:true}`）；`renderer.stats()` 新增 `auto2d / autoLearned2d / touchDevice / autoLastFps / glStage`；`renderer.auto2dReason()` 的原因文案显示在设置面板「引擎信息」里。WebGL 后处理：`#lvStage` 尺寸 = `_glSize()`（CSS 像素；高清画质 `min(1.5, view.dpr)` 倍），纹理 `_texW×_texH` 仍 = 主画布设备像素；片元着色器用 `uNoise`（64×64 噪声纹理）替代 `hash()`，`uBand / uNt / uScr` 由 CPU 每帧经 uniform 传入，色散仅「高清」开启。
- 单测：`cd rust/lvengine && cargo test`（102 项：时间 / DRS / pacing / profiler / 随机源 rng / 内容校验 CRC32 / 碰撞查询 query / 导航流场 + A* 寻路 nav / 摄像机 camera / 输入映射 input / 补间动画 anim / 碰撞求解 physics / 场景 / 引擎状态机 / JSON 结构）

引擎设置（已接入设置面板左列「引擎」栏，写入本地存档）：

- **渲染后端**：`自动`（按设备探测）/ `WebGL` / `Canvas2D` 三选一
- **动态分辨率**：开 / 关（默认开；开启后由引擎 DRS 按帧时间自动升降内部分辨率，取代原先只能单向降级的旧自适应逻辑；关闭则保持满分辨率，旧自适应兜底）
- **性能浮层**：开 / 关（顶部实时显示 FPS、1% low、update / render / present 分阶段耗时、子步数、场景、当前缩放、dpr、动态系数）
- 下方实时显示引擎版本、当前后端（含 GL 渲染器字符串）、固定步长、本场景内部分辨率缩放（含场景 × 动态系数）与当前场景

调试：`LV_DEBUG.engine()` 引擎快照，`LV_DEBUG.engineSelftest()` 健康自检，`LV_DEBUG.setBackend('gl'|'2d'|'auto')` 强制切换渲染后端，`LV_DEBUG.engineScenes()` 查看场景。

> 实测（无 GPU 的 headless SwiftShader 环境，1440×900，仅供参考）：大厅序幕 22.0 → 43.2 → **58～60.5 fps**（静态世界一次烘焙 + 每帧 1:1 整数像素直贴；徽记去掉 `drop-shadow` 滤镜改用径向渐变光晕；标题 glitch 重影改为每 3.6 秒只闪现 0.5 秒；场景像素预算 0.70×）；基地 **59.3～60.7 fps**（DRS 进场预热 12 帧后自适应到 0.76×～0.84×，稳态 p95 16.8ms）；章节战斗 **60 fps**（DRS 稳态 0.84×，180 帧窗口 1% low 59.5）；1600×720 / 1280×720 / 1366×768 / 844×390 大厅均 58～60.5 fps，1920×1080 稳态 59.7（p95 16.8ms）。在带硬件 GPU 的设备上 `auto` 会自动启用 WebGL 后处理后端，满分辨率即可满帧。

> 界面适配：短宽屏断点 `bp-shortwide` 放宽到高度 ≤ 800px（覆盖 1600×720 / 1366×768 / 1280×720 / 1024×768 / 844×390 等横屏），大厅菜单改为纵向可滚动（隐藏滚动条），已实测 9 种视口无裁切。

## Android APK

| 项目 | 说明 |
| --- | --- |
| 包名 | `com.lambvespers.game` |
| 版本 | v1.5.0（versionCode 16） |
| 兼容 | Android 7.0+（minSdk 24），targetSdk 34 |
| 体积 | 约 1.5 MB（内嵌完整游戏（含内嵌 wasm 内核）+ `liblvengine.so` × 2 ABI） |
| 签名 | `android/keystore/lamb-vespers.jks`（alias / storepass / keypass 均为 `lambvespers`） |
| 权限 | `INTERNET`、`VIBRATE`（页面本身不加载网络资源，`INTERNET` 仅用于原生后台线程静默拉取线上更新） |

原生部分（Java + Rust，零第三方 Java 依赖、Rust 仅 std + `jni` crate，见 [`MainActivity.java`](android/app/src/main/java/com/lambvespers/game/MainActivity.java) / [`LVNativeBridge.java`](android/app/src/main/java/com/lambvespers/game/LVNativeBridge.java) / [`rust/lvengine`](rust/lvengine)）：

- **离线优先 + 后台静默更新**：启动直接 `loadUrl` 内置完整版 `assets/index.html`（或上次校验通过的 `files/update/index.html`），不等待网络、不弹任何提示；原生 daemon 线程每 6 小时最多一次拉取 GitHub Pages 最新页面（连接 12s / 读取 20s），校验（≥200000 字节 / 含 `LVEngine` 与 `</html>` / MD5 与当前生效页不同）通过后写入更新文件，下次启动生效
- **Rust 原生引擎**：`liblvengine.so`（arm64-v8a + armeabi-v7a）经 `LVNativeBridge` 注入 `window.LVNative`，见上文「Rust 原生内核」；若某设备加载不了 `.so`（`ok()` 返回 false），页面自动改用 `assets/index.html` 内嵌的 `lvengine.wasm`（同一份 Rust 内核）继续运行，不会回退到任何 JS 引擎
- `assets/index.html` 即仓库根目录的 `index.html`
- 锁定横屏（`sensorLandscape`，正反横屏均可）；沉浸式全屏、刘海/挖孔屏铺满（shortEdges）、屏幕常亮
- **系统返回键 = ESC**：局内先关面板 / 暂停 / 返回上一级；在最外层菜单时把 App 切到后台而不是杀进程
- 切到后台自动暂停并挂起 WebView 定时器（省电、不继续出声），回到前台恢复
- 禁用长按菜单 / 缩放 / 过滚动回弹，忽略系统字体缩放，保留 `localStorage` 本地存档
- 自适应图标 + 全密度 PNG 图标（`android/tools/gen_icons.py` 生成）

## 构建 APK

无需 Gradle，只需 JDK 17、Android SDK（build-tools + platform + NDK）与 Rust（stable + `aarch64-linux-android` / `armv7-linux-androideabi` target）：

```bash
bash rust/build_wasm.sh               # 构建 lvengine.wasm（rust/lvengine.wasm，内嵌网页版内核用；build.py 打包 index.html 时需要）
bash rust/build_android.sh            # 交叉编译 Rust 内核 → android/app/src/main/jniLibs/<abi>/liblvengine.so
cd rust/lvengine && cargo test        # （可选）宿主单测
cd ../.. && ANDROID_HOME=/path/to/android-sdk VERSION_NAME=1.5.0 VERSION_CODE=16 bash android/tools/build_apk.sh
# 带 .so 一起打进 APK（lib/<abi>/liblvengine.so，不压缩存储 + zipalign -p 对齐）
```

产物在 `android/build/lamb-vespers-v<版本>.apk`，并自动同步一份到 `apk/` 目录。
也可以用 Android Studio 打开 `android/` 目录（AGP 7.4.2）。推送后 GitHub Actions（`.github/workflows/build-apk.yml`）会自动重新构建并上传 APK 工件。

### 更新游戏页面

```bash
cp index.html android/app/src/main/assets/index.html   # 同步网页版到 APK 资产
ANDROID_HOME=/path/to/android-sdk bash android/tools/build_apk.sh
```

修改 `VERSION_CODE` / `VERSION_NAME`（脚本里的 `VERSION_CODE`、`VERSION_NAME` 环境变量，或 `android/app/build.gradle`）即可发布新版本；同一把签名密钥保证可覆盖安装。

## 目录结构

```
.
├── index.html                 # 单文件游戏（GitHub Pages 直接托管）
├── apk/                       # 预构建的 APK 安装包
├── rust/
│   ├── build_android.sh       # Rust 内核交叉编译脚本（NDK clang linker → jniLibs）
│   ├── build_wasm.sh          # Rust 内核 wasm32 构建脚本（→ rust/lvengine.wasm，内嵌 index.html 当网页版内核）
│   ├── lvengine.wasm          # 内核的 wasm32 产物（build.py 把它 base64 内嵌到页面 <script id="lvWasm">）
│   └── lvengine/              # LVEngine Rust 原生内核 crate（time/drs/pacing/profiler/scenes/engine/rng/hash/query/nav/camera/input/anim/physics/jni_api/wasm_api + 单测）
├── android/                   # 原生 Android 工程
│   ├── app/src/main/
│   │   ├── AndroidManifest.xml
│   │   ├── java/com/lambvespers/game/MainActivity.java
│   │   ├── java/com/lambvespers/game/LVNativeBridge.java   # JS ↔ Rust 桥（@JavascriptInterface + JNI）
│   │   ├── jniLibs/<abi>/liblvengine.so                    # Rust 内核产物（arm64-v8a / armeabi-v7a）
│   │   ├── assets/index.html  # = 根目录 index.html
│   │   └── res/               # 图标、主题、字符串
│   ├── keystore/lamb-vespers.jks
│   └── tools/
│       ├── build_apk.sh       # aapt2 + javac + d8 + zipalign + apksigner 直构脚本
│       └── gen_icons.py       # 图标生成
└── .github/workflows/build-apk.yml
```

## 版本

- **v1.5.0（APK v1.5.0 · versionCode 16）**：**引擎商用完备版 —— 补间动画 / 运动学碰撞求解 / A* 网格寻路三大引擎级子系统（全部在 Rust 内核）**。① **Rust 内核**：新增 `anim.rs`（512 容量 Tween 池 + 14 种缓动 + delay / yoyo / loop / 分组取消 / 跨趟 overshoot 保护）、`physics.rs`（圆体运动学求解：≤7px 子步 + 2 遍顺序推出 + 世界边界钳制，不隧穿；最深穿透探测 `overlap`）、`nav.rs` 增补 A* 网格寻路（octile 启发 + 二叉堆 + DDA 视线贪心拉直 + 最近自由格回退 + 最优代价 `cost`；默认展开上限提升到 120000 以覆盖 440×320 合图网格）；`engine.rs` 自检 11→14 项（新增 补间动画 / 碰撞求解 / 网格寻路（Rust））；Rust 单测 78→**102** 项。② **双桥**：wasm 新增 17 个导出（`lv_anim_*` 12、`lv_phys_*` 3、`lv_nav_find_path / lv_nav_path_stats` 2）+ op 21/22/23；JNI 新增 **17 个导出（62→79）**，`LVNativeBridge.java` 新增 17 个 `@JavascriptInterface`（共 82 个）；`engine.js` 升 1.5.0，新增 `LVEngine.anim / physics` 模块、`nav.findPath / pathStats`、`info()` 三字段、浮层 `补间 N · 物理 M`、自检 27→**33** 项。③ **游戏真实接入**：`combat.js` 闪避位移改由 `physics.move` 求解（空地 150px 位移、贴墙停在墙前 `wall.x − r`、贴地图边界钳回 `[r+2, W−r−2]`，动态规则仍叠一层 JS 兜底）。④ **验证**：专项 33 项全过（14 种缓动 182 点对拍最大误差 2.2e-16、合成世界 70 例移动 + 12 例穿透与 JS 同式参照 0 差异、合成 21 对 / 第一幕 10 对 / 基地 8 对随机寻路 A* 代价与 Dijkstra 最优代价 0 差异且路点 LOS 全合法、闪避三项接入、第一幕与基地 60fps 自检 33 项全过）+ 引擎回归与子系统回归全过 + 全程无 JS 报错；APK 静态校验（versionName 1.5.0 / versionCode 16、79 个 JNI 符号 × 2 ABI、assets/index.html 与根一致、zipalign）。

- **v1.4.0（APK v1.4.0 · versionCode 15）**：**引擎商用完备版 —— 导航流场 / 2D 摄像机 / 输入映射三大运行期子系统（全部在 Rust 内核）**。① **Rust 内核**：新增 `nav.rs`（32px 格导航网格烘焙 + 8 邻域 BFS 流场 + 3 步前瞻方向 + 有界搜索）、`camera.rs`（指数跟随 + 边界钳制 + trauma 震屏 + 冲击缩放，随机抽样走引擎随机源）、`input.rs`（动作/键位独占绑定 + 按下/松开边沿 + 摇杆死区/曲线整形），`engine.rs` 接入并新增自检 8→11 项；Rust 单测 53→**78** 项。② **双桥**：wasm 新增 35 个导出（`lv_nav_*` 12、`lv_cam_*` 8、`lv_input_*/lv_stick_*` 15）+ op 18/19/20；JNI 新增 **33 个导出（29→62）**，`LVNativeBridge.java` 新增 33 个 `@JavascriptInterface`（共 63 个）；`engine.js` 升 1.4.0，新增 `LVEngine.nav / camera / input` 模块、`info()` 三字段、浮层 `流场 N次/M格`、自检 21→**27** 项。③ **游戏真实接入**：`core.js` 导航流场/方向改走 `nav.flow/nav.dir`（第一幕 128×62 网格与 JS 精确点语义逐格 0 差异、流场 dump 全等、方向 480+80+100 点 0 差异；基地合图 440×320 网格、320 格 maxD=56 有界流场逐格一致），键位表同步进内核（12 动作 / 13 键位）且 `keydown/keyup` 实时入核；`combat.js` `updateCamera` 由引擎 `camera.step` 驱动（震屏/冲击/受伤取大/传送 snap 全接手，`G._camEngine` 接管标志），`render.js` 改读引擎偏移与缩放；`ui.js` 左摇杆走 `input.stick`。④ **验证**：专项 47 项全过 + 两份回归全过 + 基地合图 60fps 无回退 + 全程无 JS 报错；APK 静态校验（versionName 1.4.0 / versionCode 15、62 个 JNI 符号 × 2 ABI、assets/index.html 与根一致、zipalign）。

- **v1.3.8（APK v1.3.8 · versionCode 14）**：**碰撞查询服务（Rust 均匀网格宽相位 + 精确线段通道 / 射线命中）**。① **Rust `query.rs`**：静态碰撞体注册表（kind 0 墙 / 1 矩形 / 2 圆）+ 均匀网格宽相位（160px 格、外扩 40px、`stamps` 去重、4096 碰撞体 / 262144 格上限，`pad>maxPad` 自动回退全量）；`segment_blocked` 判定带半径 pad 的胶囊通道（矩形按 rect⊕disk(pad) 圆角膨胀、圆按 r+pad，起点在膨胀区内按离开距离 ≤12px 擦边放行、深穿才阻挡）；`raycast` 返回最近命中（`t` 像素距离、命中点、法线、命中体 id）；`stats_json` 统计 segs/rays/blocked/hits/visited。② **双桥**：wasm 新增 `lv_col_begin/lv_col_box/lv_col_circle/lv_col_end/lv_query_clear/lv_query_ray/lv_hit_*` 与 op 17 queryStats；JNI 新增 11 个导出（18→29 个），`LVNativeBridge.java` 新增 11 个 `@JavascriptInterface`（19→30 个）；`engine.js` 新增 `LVEngine.query`（`load/clear/ray/stats/ready`），`info()` 增 `query` 字段、性能浮层追加 `查询 N段/M束`。③ **游戏接入**：`core.js` 每次 `buildSolidGrid()` 自动 `uploadQueryWorld()` 上传当前地图（第一幕 139 碰撞体 · 基地合图 529 碰撞体，网格 88×64）；`pathClear / pathClearFor / hasLOSNoWalls` 改走 `query.clear`，`hasLOS` 走 `query.clear` + 动态闸门矩形 `segHitsRect` 精确相交；`combat.js` 的 `castPlayerRay` 改走 `query.ray`——射线到墙即停，弹着点精确落在墙面（原来 8px 步进采样，命中点会埋进墙里 0~8px）。旧采样循环仅作 `query` 未就绪时的回退保留。④ **自检**：Rust 自检 7→8 项（新增「碰撞查询（Rust）」）、JS 自检 11→12 项（新增「碰撞查询（引擎）」），`LVEngine.selftest()` 19→21 项；Rust 单测 40→53 项。验证：合成小世界逐项语义（穿墙/skipWalls/pad 欧氏距离/圆角膨胀/起点擦边/射线法线与最近优先）+ 基地 529 碰撞体 142 条随机线段与 0.5px 稠密采样参考 0 差异 + hasLOS/pathClear/hasLOSNoWalls 与 `query.clear` 300 组 0 差异 + 第一幕 5 扇闸门闭合/打开视线 + `castPlayerRay` 弹着点误差 <0.01px + 真实开火链路 + 第一幕 1 秒 60 帧 + 引擎/子系统两份回归全过。

- **v1.3.7（APK v1.3.7 · versionCode 13）**：**引擎存档服务（Rust CRC32 校验 + 备份槽自愈）**。① **Rust `hash.rs`**：CRC32（IEEE，查表法）+ `Crc32Acc` 分段累计器 + `hex8`，标准向量单测（`123456789 → cbf43926`）。② **wasm 新增 JS→Rust 字节通道**：64 KiB 输入缓冲 `lv_in_ptr/lv_in_cap` + `lv_crc_begin/lv_crc_update/lv_crc_end`（大字符串按块喂入）；**JNI 新增 `nativeCrc32`**（17→18 个导出），Java 桥新增 `crc32(String)`；`engine.js` 的 wasm api 暴露统一 `crc32(str) → u32`。③ **`LVEngine.storage`**：存档写成信封 `{lv:1, sum, len, data}`（CRC32 对 data 的 UTF-8 字节）；读档校验失败自动回退备份槽 `key~bak` 并自愈主槽；旧版裸 JSON 存档原样兼容并在下次写入时升级；`save` 只把通过校验的主槽挪进备份槽；`info().storage` 统计写档/读档/损坏/自愈/旧档。④ **游戏存档接入**：`core.js` 的 `loadSave()` / `writeSave()` 改走 `LVEngine.storage`（键 `lamb_vespers_save_v1`），旧存档无缝兼容。⑤ 自检：Rust 自检 6→7 项（新增「内容校验（Rust）」），`LVEngine.selftest()` 17→19 项（新增「存档校验（引擎）」）；Rust 单测 36→40 项。

- **v1.3.6（APK v1.3.6 · versionCode 12）**：**引擎子系统补全（cull / spatial / assets / rng）**。① **Cull 视野裁剪管理器**（`LVEngine.cull`）：`drawWorld` 每帧 `cull.begin(camX,camY,vw,vh,60)` 复用同一块 `vis` 矩形；`inVis(x,y,m,vis)` 见引擎标记直接走 `cull.test()`，逐帧统计「测试 / 可见 / 裁掉」与累计裁剪率（`info().cull`、性能浮层 `裁剪 裁掉/测试`）；外部临时 vis（大厅烘焙）自动走原纯比较。② **Spatial 均匀空间网格**（`LVEngine.spatial.Grid`）：碰撞宽相位网格收编为引擎模块，`buildSolidGrid()` 改由 `Grid.addBox/addCircle` 登记（160px 格、外扩 40px，与原 `put()` 同款钳制，`sgridCells` 结构与热路径不变），`info().spatial` 给出格数 / 碰撞体 / 登记槽 / 单格最多。③ **Assets 离屏资源登记**（`LVEngine.assets`）：外环地块缓存 `rim` 与基地背景缓存 `bgCache` 统一登记 / 淘汰注销，`info().assets` 按组统计张数与估算内存（MB）。④ **Rng 确定性随机源（Rust `rng.rs` · SplitMix64）**：种子 / 状态 / 抽样计数都在内核（wasm op 14/15/16、JNI `nativeRngSeed/nativeRngNext/nativeRngStats`，JNI 导出 14→17 个）；`LVEngine.rng` 提供 `seed/next/range/int/chance/pick/stats`，启动用时钟播种、震屏抖动改用引擎随机源；`info().rng`、浮层 `随机 N`。⑤ `LVEngine.selftest()` 12→17 项（Rust 自检 5→6 项：新增「随机数发生器（Rust）」，原生侧 6→7 项；JS 新增「视野裁剪（引擎）」「空间网格（引擎）」「资源缓存（引擎）」「随机源已接通（引擎）」4 项）；Rust 单测 31→36 项。

- **v1.3.5（APK v1.3.5 · versionCode 11）**：**渲染期视野裁剪（看不到的地方不渲染）**。`drawWorld` 里的 `vis` 视野矩形（视口 + 60px 余量）此前只覆盖了部分系统，这轮把漏掉的全部补齐：① **围墙角楼/门柱**：`drawBaseWalls` 的 11 座 `hubTower`（每座含渐变、描边、灯位几十次路径操作）此前无条件全画 → 逐座按 `inVis(cx, cy, size+96)` 跳过，基地中心一帧只画视野内那 1 座；② **大门门体**：`drawGates` 第一轮循环此前画全部 `G.gates` → 按门体包围盒裁剪；③ **瞬时特效**：`drawTracers`（按线段包围盒）、`drawSlashes`（按 `range`）、`drawRings`（按 `r1+w`）、`drawHitMarks`、`drawAfterimages` 逐项裁剪；④ **BOSS**：`drawBoss` 增加 `r*5.4+140` 包围盒（含红光与眩晕星环余量）裁剪。验证：在基地里一次性塞入 300 个视野外特效（60 弹道+60 斩击+60 圈+60 命中标记+60 残影），逐帧 Canvas 操作数 1972.9 → 1977.0（≈+0.2%，等于完全没画）；同数量放到视野内作对照为 5276.7（+3300，证明视野内的照常绘制）；同时 `hubTower` 调用 11 次/帧 → 1 次/帧；全量回归（大厅 33 项 / 引擎 4 个探针 / 原生桥 / 存档 / 综合探针 / APK 资产端到端）与 v1.3.4 一致全过；Rust 单测 31 项。

- **v1.3.4（APK v1.3.4 · versionCode 10）**：**移动掉帧专项优化（针对「移动时帧率不到 20」）**。在 headless Chromium 里用 CPU×6 降速 + 逐函数计时/CDP 采样找出移动路径上的真实热点后逐项处理：① **实体碰撞粗筛**：`resolveEntity` 先用圆-矩形包围盒内联判交，再把窄相位交给 `hitRectPad`（语义与旧版逐项相同，测试与全量实体行为回归通过）；② **合图流场改有界 BFS**：`computeFlow` 在合图（基地/外环/港区/公路/大桥）只展开玩家周围 56 格（≈1790px，超出范围的羔羊沿用直流/巡逻，不寻路），`updateFlow` 改「累计位移 > 88px 或 0.16s」才重算——单次 17.9ms → 0.9ms；③ **远距离羔羊休眠**：合图里未警觉、非 boss、非任务目标且距玩家 > 1600px 的羔羊跳过逐帧 AI/碰撞（走近、被打或警觉立即唤醒）；④ **外环地块烘焙减负**：`RIM_TILE` 512 → 256（画布像素=世界像素，清晰度不变）单块成本降到约 1/4，缓存上限 58→120、预取门槛 50→100 且节流 ≥400ms 一块，消除 40ms+ 的烘焙尖峰；⑤ **滚动背景缓存**：新增 `hubBgCache / _hubBgPaintRect / drawWorldBgCached`，把视口 + 64px pad 的静态背景（合图地面/水域/道路与章节底图）合成到设备像素双画布，每帧 1:1 直贴；镜头走出 pad 时把旧缓存 1:1 平移拷到另一张画布再只重画四条边带（带世界原点回算，对拍逐像素 diff=0）；⑥ **静态碰撞均匀网格**：`solidStaticPad / solidStaticNoWallsPad` 从逐次扫 529 个碰撞体改为 160px 网格查表（`buildNav()` 重建；pad>40 回退全量），`pathClear / hasLOS / mindSteer` 同步受益（随机 6000 点 × 7 种 pad 与全量扫描逐点等价，0 差异）；⑦ **Rust `drs.rs` 低帧快速响应**：窗口由「满 30 帧」改为「30 帧或累计 ≥420ms 且 ≥8 帧即结算」，严重帧（间隔 >1.9× 预算或工时 >1.5× 预算）直接降 0.14、冷却 260ms，`lastReason` 标「/ 严重」；新增单测 `low_fps_drops_fast_with_time_window`（Rust 31 项）。实测（headless SwiftShader，CPU×6 降速，844×390 dpr2，自动档）移动时：基地中心 17.0→45.8fps、北外环 56.0、港区 38.5→40.0、东公路 60.0、南海面 60.0、西外环 42.2→51.8、第一幕 23.2→45.8、第二幕 27.5→34.2 fps；`drawHubBackground` 9.5→0.6ms/帧、`updateEnemy` 0.75ms/帧、`computeFlow` 0.9ms/次。

- **v1.3.3（APK v1.3.3 · versionCode 9）**：**修复「全四幕通关后仍显示旧大厅（进度 0/4 · 各章未通关）」**。根因：`#menu` 静态模板默认可见，且 `closeHowto / closeSettings / ESC(intro)` 三处直接 `showOnly('menu')` 绕过 `showMenu()` 的「已进基地直接回基地」守卫与 `updateChapterSelect()` 刷新；一旦初始化有一步异常，未经刷新的静态 0/4 模板（各章「未通关 ▶」）就会留在屏幕上。修复：① `body.html` 的 `#menu` 默认 `hidden`，只有脚本按真实存档刷新完章节选择后才由 `showMenu()` 显示（静态模板永不露出）；② 三处绕过统一改走 `showMenu()`（已解锁基地直接 `startBase`，未解锁则刷新进度后再显示大厅）；③ **存档自愈**：`loadSave()` 里只要 `cleared[1..4]` 全真就视为已抵达基地（`baseUnlocked=true`）并写回 localStorage，`showMenu()/initUI()` 也按 `baseUnlocked || allChaptersCleared()` 判定；④ `initUI()` 各步 try/catch 隔离、`updateChapterSelect()` 必执行，`startBase` 异常时退回「已刷新过的大厅」；⑤ 设置面板 ESC 关闭不再限 `appState==='paused'`（大厅里从设置返回也生效）；⑥ 新增 `window.__lvBootErrs / __lvBootOk` 与 `LV_DEBUG.bootReport()` 启动自检。验证：新写 `test_133_lobby` 33 项（全新存档 02~04 显示 🔒 未解锁；`baseUnlocked:false` / 缺字段旧存档直接进基地并写回 true；手册 / 设置 / ESC intro 三处绕过不再回静态大厅；`startBase` 抛错回退已刷新大厅并记录错误）；`diag_save` / `probe_engine5` / `probe_engine4` / `probe_native` / `probe_engine2` / `probe65` / `t33` / APK 资产端到端全过；Rust 单测 30 项。
- **v1.3.2（APK v1.3.2 · versionCode 8）**：**移动端掉帧修复（「移动时连 20 帧都不到」）**。① **`auto` 后端策略**（`chooseBackend`）：触屏/移动设备在 `auto` 下默认走 **Canvas2D**（WebGL 后处理每帧要把 2D 主画布 `texSubImage2D` 上传成纹理，Android WebView 上很多机型是同步读回 GPU→CPU→GPU，帧率会被拖到 20 以下）；桌面软件渲染仍 2D、桌面硬件 GL 保持 WebGL；设置里手动选 `WebGL` 始终生效。② **auto 看门狗**（`loop._tickNative` + `renderer.autoFallback2d`）：`auto` 且当前 WebGL 时，游玩中每 50 帧按真实帧到帧间隔结算 fps，连续 2 个窗口 < 40 → 自动落到 Canvas2D + `drs.reset()`，写 `localStorage.lvAuto2d=1` 记住（下次启动直接 2D）；显式 `gl`/`2d` 时看门狗不动作，帧率达标也不误切。③ **WebGL 后处理减负**：`#lvStage` 从设备像素改为 **CSS 像素**（高清最多 1.5×，全屏片元开销按 dpr² 下降，`uDpr = stage.width/view.w`）；片元着色器**去掉全部逐像素 `sin()` 哈希** —— 颗粒改采样 64×64 噪声纹理（`NEAREST+REPEAT`），亮带位置 `uBand`、颗粒换帧序号 `uNt`、随机闪痕 `uScr` 全在 CPU 每帧算好传 uniform；色散（3 次采样）只在「高清」开启。④ **Rust `time.rs` 自适应步数上限**：平滑帧间隔 > 28ms（≈36fps 以下）时单帧最多补 2 步（原 3 步），防低端机螺旋掉帧，新增单测 `slow_frames_cap_catchup_steps`（共 30 项）。另：Canvas2D 滚动亮带改预烘焙 4×64 渐变条带 `drawImage` 拉伸，省掉每帧 `createLinearGradient` + 全宽渐变栅格化。验证：Rust 30 项单测；`probe_engine5`（新，24 项：桌面 auto · 强制 GL 新着色器无报错 stage=CSS/纹理=设备像素 · 触屏 auto→2D · 看门狗触发+事件 · 学习记忆跨重载 · 显式 gl 不触发 · 帧率达标不误切）全过；`probe_engine4`（31 项）、`probe_native`（30 项）、`probe_engine2`、`probe65`、`t33` 全过；APK 资产端到端 `chk132` + 静态校验（badging 1.3.2/8、双 ABI `.so` 14 符号 Stored、zipalign、assets md5 与 index.html 一致）。性能（SwiftShader 软渲染）：WebGL 章节 idle 40→59.3fps、move 53.2fps@×0.76→**60.4fps@×1.0**；Canvas2D 路径与 CPU×7 降速 44.6fps 与 v1.3.1 持平无回退。
- **v1.3.1（APK v1.3.1 · versionCode 7）**：**删除引擎的 JS 回退——LVEngine 内核只由 Rust 执行**。`engine.js` 里那套 Time 固定时间步时钟 / DRS 状态机 / pacing 帧时间遥测 / Profiler 采样 / 主循环 `_tickJs` / `drs.feed` / `time._sample` / `profiler.endFrame` 全部删除（文件从 ~49 KB 缩到 ~44 KB，JS 侧只剩渲染、DOM、音频与调用原生内核的薄胶水层）；`ui.js` 里旧的 `requestAnimationFrame(frame)` 兜底循环一并移除。内核载体两种、代码同一份：APK 走 `window.LVNative`（JNI → `liblvengine.so`）；浏览器走 `index.html` 内嵌的 `<script type="application/octet-stream" id="lvWasm">`（`rust/lvengine.wasm` 的 base64，同步实例化、接口与 JNI 桥同名同参）。两者都没有（WebAssembly 被禁用且无原生桥）或内核运行中抛异常 → `LVEngine.available=false` / `core=halted`，不启动引擎、不出帧、不兜底，显示全屏提示层 `#lvEngGate`（「LVENGINE · RUST CORE REQUIRED / 引擎内核未启动」）。Rust 内核 1.3.1：`info_json` 增加 `kind`（jni/wasm）与对应 `lib`，`jni` 依赖改为仅 `target_os = "android"`；`selftest()` 6 项原生检查 + 6 项场景/渲染检查。验证：Rust 宿主单测 29 项；Playwright 专项 `probe_engine4`（真实页面内嵌 wasm 内核：core=rust/nativeKind=wasm、JS 实现均已删除、45/30 帧上限实测 45.5/30.0、渲染钩子注入 24ms 工时 → Rust DRS 降档 ×0.84 + resizeView、恢复后升档 ×0.88、离开章节复位 ×1.0、无原生内核环境 → 提示层 + 0 帧 + loop.start() 无效）全过；JNI 桥路径 `probe_native`（含桥异常 → 停止 + 提示层、`ok()=false` → 自动改用内嵌 wasm 内核）全过；`probe_engine2` / `t33`（60.7 fps）/ `probe65` 回归全过；APK 资产端到端（JNI 桥路径 + 无桥走内嵌 wasm + lvWasm base64 与 `rust/lvengine.wasm` 逐字节一致）+ APK 静态校验（badging 1.3.1/7、lib 双 ABI Stored 且 14 个 JNI 符号、zipalign、assets md5 与 index.html 一致）。
- **v1.3.0（APK v1.3.0 · versionCode 6）**：**引擎内核改为原生代码（Rust）**——新增 `rust/lvengine` crate（`liblvengine.so`，arm64-v8a + armeabi-v7a）与 `LVNativeBridge` JNI 桥（`window.LVNative`）：固定时间步时钟 / 帧率上限节流 / 动态分辨率 DRS 状态机 / 帧时间遥测 / 剖析器 / 场景上下文全部由 Rust 执行，每帧 1 次 `tick()` 桥调用；JS 侧保留渲染 / DOM 与无原生库时的同款 JS 回退（桌面浏览器照旧），原生调用异常会自动回退 JS 内核。引擎版本 LVEngine v1.3.0：设置面板显示「原生内核：Rust liblvengine.so v1.3.0」，性能浮层前缀 `Rust核`，`selftest()` 增加 6 项原生检查。验证：Rust 宿主单测 29 项 + 用 wasm32 版真内核冒充 `window.LVNative` 的 Playwright 端到端联调（启动 / 场景同步 / DRS 开关 / 30fps 原生节流 / CPU 节流下 Rust DRS 真实降档并 resizeView / 离开场景复位 / 浮层 / 桥异常回退 / 无桥回退）+ JS 回退回归 + APK 静态校验（badging / dex 含桥类与 `addJavascriptInterface` / `lib/` 双 ABI ELF / zipalign / assets md5）。
- **v1.2.2（APK v1.2.2 · versionCode 5）**：离线优先 + **后台静默更新**：启动仍秒开内置完整版（不等待、不弹任何提示，去掉了 v1.2.0 的 1.3s/1.7s 探测超时与 Toast）；原生后台线程按国内网络给足超时（连接 12s / 读取 20s）拉取 GitHub Pages 最新页面，每 6 小时最多一次，校验（大小 / 含 LVEngine / 结尾闭合 / MD5 与当前生效页比对）通过后写入 files/update/index.html，**下次启动自动生效**（同为 file:// 源，本地存档共用；若覆盖安装的新 APK 内置版更新则自动回到内置版）。
- **v1.2.1（APK v1.2.1 · versionCode 4）**：Android 壳改为**纯离线内置版**——启动直接加载 assets 内嵌完整游戏（不再探测 GitHub Pages、不联网、不等待、不弹超时提示），清单去掉 INTERNET / ACCESS_NETWORK_STATE 权限，WebView 开启 `blockNetworkLoads`，打开即玩；内置页面与 v1.2.0 相同（LVEngine v1.2.0 + 满帧优化 + 桥下通航 + WebGL 着色器加固）。
- **v1.2.0（APK v1.2.0 · versionCode 3）**：Android 壳升级为「在线优先 + 内置完整版兜底」：启动时后台快速探测 GitHub Pages（HEAD，1.3s 超时），可达则带时间戳参数加载线上最新页（绕过 WebView 的 HTML 缓存，更新网页即生效）；探测失败 / 9s 加载超时 / HTTP 错误 / 证书错误时立即切到 assets 内嵌离线完整版——离线版随本版重建，内置 LVEngine v1.2.0 引擎、满帧优化与望潮大桥桥下通航（旧 APK v1.0.0 无引擎、v1.1.0 内置离线版为引擎 v1.0.0，断网回退时看不到新引擎）。LVEngine 新增 **DRS 动态分辨率**（游戏场景内按帧时间自动升降内部分辨率 0.55×～1.0×，降快升慢带滞回与冷却）、**帧时间遥测**（p95 / p99 / 1% low / 卡顿计数）、设置面板「动态分辨率」开关并持久化；修复 `drs.reset()` 后画布尺寸不同步的缺陷。
  - **满帧修订**：大厅序幕改为「静态世界一次烘焙 + 每帧 1:1 像素直贴」（并固定取黑水牧场底图/陈设，修复读档进基地后回大厅烘焙取错底图的问题）；徽记光晕去掉 `filter:drop-shadow`、标题故障重影改为定时闪现；大厅场景加 `pixelBudget`；DRS 增加掉帧判据、进场 12 帧预热与上调指数退避（连降后需要更多连续快窗口才回升），修复负载抖动时过度降档。
  - **桥下通航**：移除望潮大桥桥体的整块实心拦截，南海带 / 港池 / 外海 / 望潮岛南滩的船都可以从桥下穿过（港区两侧石护栏照常挡船）；船进入桥面投影范围时由桥面遮挡层（离屏烘焙的桥面贴图按船体裁剪绘制）盖住船身与尾流，船头船尾进出时露出/隐藏自然，镜头与底图无接缝。
  - **WebGL 着色器加固（移动 GPU 兼容）**：片元着色器里 `smoothstep(edge0 > edge1)` 反序调用改为 `1.0 - smoothstep(...)`，滚动亮带的 `pow(负底数, 2.0)` 改为 `bd * bd`——GLSL ES 规定这两种写法结果未定义，部分手机 GPU 会算出 NaN/整条亮带发黑；改后桌面与手机 WebGL 渲染结果一致（Canvas2D 后端不受影响）。
- **v1.1.1**：LVEngine 新增场景级渲染缩放 `renderScale`（大厅序幕 0.75×，切场景自动恢复 1.0×）；短宽屏断点放宽到高度 ≤ 800px、大厅菜单可纵向滚动，修复 1600×720 等横屏下章节选择/说明文字被裁切。
- **v1.1.0**（versionCode 2）：Android 壳改为加载 GitHub Pages 线上页面 + 断网回退离线版；网页端接入自研引擎 **LVEngine**（固定时间步循环 / 场景管理 / 双后端合成渲染器 / 性能剖析器）。
- **v1.0.0**（versionCode 1）：首个 Android APK 版本（完全离线壳），对应网页版「望潮大桥从基地港区直接起桥 + 桥面加宽」。