# 血羔晚祷 · LAMB VESPERS

复古邪典（cult）俯视角射击小游戏 —— 单文件 HTML5 游戏（自研引擎 **LVEngine** 驱动）+ 原生 Android 在线壳 APK。

- 🎮 **在线试玩（GitHub Pages）**：<https://qwertyuio12378.github.io/lamb-vespers/>
- 📱 **安卓 APK 下载**：[`apk/lamb-vespers-v1.2.2.apk`](apk/lamb-vespers-v1.2.2.apk)（约 0.6 MB，也可在 [Releases](../../releases) 页面下载）
- 🔗 **APK 直链**：<https://qwertyuio12378.github.io/lamb-vespers/apk/lamb-vespers-v1.2.2.apk>

![icon](android/design/icon-512.png)

## 游戏内容

- 第一章「黑水牧场」→ 第二章「圣乳工坊」→ 第三章「破晓渡口」→ 第四章「霓虹都会」，通关后进入「破晓基地」自由探索模式
- 变异的羊群各怀意识、行动不可预测；多形态精英羊 + 章节 Boss
- 手枪 / 霰弹 / 冲锋枪 / 步枪（含 95 式突击步枪）等多武器、自动换弹、武器列表与图标、食物补给、任务系统
- 破晓基地：围墙与墙顶步道、可升级设施、悬赏栏任务、驾驶汽车/船只；地图外环荒野（北岭采石场 / 盐风风车岭 / 落日镇 / 沉船海岸）+ 望潮大桥（桥下可通航，小船/渔船都能从桥底穿过，桥面会遮住船身）+ 望潮岛
- 设置：画质 / 帧率 / 自定义键位；辅助悬浮窗：无敌 / 无限子弹 / 直接下一段

## 自研引擎 LVEngine（`src/engine.js`，构建后内嵌于 `index.html` 顶部）

游戏主循环不再直接跑在 `requestAnimationFrame` 上，而是由 **LVEngine** 接管成帧：

| 子系统 | 说明 |
| --- | --- |
| Kernel | 模块注册表（`LVEngine.define/get`）、事件总线（`on/off/emit`，场景切换会广播 `scene:change`）、健康自检 `LVEngine.selftest()`、全局单例 `window.LVEngine`（v1.2.0） |
| Time / Loop | 固定时间步 **1/60 s**（每帧最多 4 个逻辑子步，追不上就丢弃积压防止螺旋卡顿）+ 引擎级帧率上限**截止时刻累加器**（45 / 120 这类非整除上限也能贴合平均帧率）+ 切后台回前台自动重同步时钟；逻辑、渲染、合成三阶段分别计时 |
| Scenes | 场景管理器：`attract`（大厅/序幕）、`chapter`、`base`、`road`、`interior`、`paused`、`boat`（晨星号离港）、`evac3d`（第一人称撤离）、`dead`、`over`，随游戏状态自动同步并触发 enter/exit 事件；**场景级内部分辨率 `renderScale` + 像素预算 `pixelBudget`**（大厅序幕：`renderScale 0.85` 且总像素预算 64 万，1440×900→0.70×、1920×1080→0.56×；切场景自动触发 `resizeView()` 并恢复） |
| DRS | **动态分辨率缩放**：只对游戏场景（`gameplay:true` 且游玩中）生效，每 30 帧结算一个窗口——JS 工时 > 预算×0.92，或帧间隔 > 预算×1.25，或窗口内掉帧（帧间隔 > 预算×1.25 的帧）≥ 3 帧时，内部分辨率 **-0.08**（冷却 900ms）；工时 < 预算×0.45 且帧间隔 < 预算×1.05 连续 2 个窗口时 **+0.04**（冷却 3500ms，且 15 秒内连续下调会让所需连续快窗口数翻倍：2→4→8…上限 480，防抖动）；范围 0.55×～1.0×，预算 = 1000 / min(帧率上限, 60)；切场景 / 复位后的头 12 帧为预热期（地图烘焙、后期层重烤）不参与结算；切场景 / 改画质 / 改帧率自动复位 1×；`LVEngine.drs.stats()` 可查当前系数与升降次数 |
| Renderer | 双后端合成器，`auto` 自动选择：**WebGL 后端**（`#lvStage` 整屏片元着色器：色散 / 扫描线 / 滚动亮带 / 动态胶片颗粒 / 划痕 / 暗角 / S 形调色 / 受伤红屏 / 酸液绿屏，`texSubImage2D` 纹理复用上传）；**Canvas2D 后端**（预烘焙离屏后期层按设备像素 1:1 直贴 + 双噪声帧交替，替掉原来 4 层 DOM `mix-blend-mode` 混合特效，检测到 SwiftShader 等软件渲染或 WebGL 不可用时自动选用）；撤离过场的“只留扫描线”后期由场景管理器 `scanOnly` 驱动 |
| Profiler | update / render / present 分阶段 EMA 耗时、FPS、当前场景缩放（`sceneScale`）；**帧时间遥测**（最近 180 帧环形缓冲：均值 / p95 / p99 / 1% low / 卡顿次数）；`LVEngine.profiler.overlay(true)` 或 `LV_DEBUG.engineOverlay()` 打开性能浮层；`LV_DEBUG.engine()` 查看快照 |
| Pool | 通用对象池（`acquire/release/stats`） |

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
| 版本 | v1.1.0（versionCode 2） |
| 兼容 | Android 7.0+（minSdk 24），targetSdk 34 |
| 体积 | 约 0.6 MB |
| 签名 | `android/keystore/lamb-vespers.jks`（alias / storepass / keypass 均为 `lambvespers`） |
| 权限 | `INTERNET`、`ACCESS_NETWORK_STATE`（加载线上页面）、`VIBRATE` |

原生部分（Java，零第三方依赖，见 [`android/app/src/main/java/com/lambvespers/game/MainActivity.java`](android/app/src/main/java/com/lambvespers/game/MainActivity.java)）：

- 单 Activity + 硬件加速 WebView **加载线上页面** `https://qwertyuio12378.github.io/lamb-vespers/`（网页更新后 App 无需重装即生效）
- **断网兜底**：主框架加载失败（无网络 / 超时 / HTTP 4xx·5xx）时自动回退到 `assets/index.html` 内嵌离线版并 Toast 提示；`assets/index.html` 即仓库根目录的 `index.html`
- 锁定横屏（`sensorLandscape`，正反横屏均可）；沉浸式全屏、刘海/挖孔屏铺满（shortEdges）、屏幕常亮
- **系统返回键 = ESC**：局内先关面板 / 暂停 / 返回上一级；在最外层菜单时把 App 切到后台而不是杀进程
- 切到后台自动暂停并挂起 WebView 定时器（省电、不继续出声），回到前台恢复
- 禁用长按菜单 / 缩放 / 过滚动回弹，忽略系统字体缩放，保留 `localStorage` 本地存档
- 自适应图标 + 全密度 PNG 图标（`android/tools/gen_icons.py` 生成）

## 构建 APK

无需 Gradle，只需 JDK 17 与 Android SDK（build-tools + platform）：

```bash
ANDROID_HOME=/path/to/android-sdk bash android/tools/build_apk.sh
# 可选：VERSION_NAME=1.0.1 VERSION_CODE=2 bash android/tools/build_apk.sh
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
├── android/                   # 原生 Android 工程
│   ├── app/src/main/
│   │   ├── AndroidManifest.xml
│   │   ├── java/com/lambvespers/game/MainActivity.java
│   │   ├── assets/index.html  # = 根目录 index.html
│   │   └── res/               # 图标、主题、字符串
│   ├── keystore/lamb-vespers.jks
│   └── tools/
│       ├── build_apk.sh       # aapt2 + javac + d8 + zipalign + apksigner 直构脚本
│       └── gen_icons.py       # 图标生成
└── .github/workflows/build-apk.yml
```

## 版本

- **v1.2.2（APK v1.2.2 · versionCode 5）**：离线优先 + **后台静默更新**：启动仍秒开内置完整版（不等待、不弹任何提示，去掉了 v1.2.0 的 1.3s/1.7s 探测超时与 Toast）；原生后台线程按国内网络给足超时（连接 12s / 读取 20s）拉取 GitHub Pages 最新页面，每 6 小时最多一次，校验（大小 / 含 LVEngine / 结尾闭合 / MD5 与当前生效页比对）通过后写入 files/update/index.html，**下次启动自动生效**（同为 file:// 源，本地存档共用；若覆盖安装的新 APK 内置版更新则自动回到内置版）。
- **v1.2.1（APK v1.2.1 · versionCode 4）**：Android 壳改为**纯离线内置版**——启动直接加载 assets 内嵌完整游戏（不再探测 GitHub Pages、不联网、不等待、不弹超时提示），清单去掉 INTERNET / ACCESS_NETWORK_STATE 权限，WebView 开启 `blockNetworkLoads`，打开即玩；内置页面与 v1.2.0 相同（LVEngine v1.2.0 + 满帧优化 + 桥下通航 + WebGL 着色器加固）。
- **v1.2.0（APK v1.2.0 · versionCode 3）**：Android 壳升级为「在线优先 + 内置完整版兜底」：启动时后台快速探测 GitHub Pages（HEAD，1.3s 超时），可达则带时间戳参数加载线上最新页（绕过 WebView 的 HTML 缓存，更新网页即生效）；探测失败 / 9s 加载超时 / HTTP 错误 / 证书错误时立即切到 assets 内嵌离线完整版——离线版随本版重建，内置 LVEngine v1.2.0 引擎、满帧优化与望潮大桥桥下通航（旧 APK v1.0.0 无引擎、v1.1.0 内置离线版为引擎 v1.0.0，断网回退时看不到新引擎）。LVEngine 新增 **DRS 动态分辨率**（游戏场景内按帧时间自动升降内部分辨率 0.55×～1.0×，降快升慢带滞回与冷却）、**帧时间遥测**（p95 / p99 / 1% low / 卡顿计数）、设置面板「动态分辨率」开关并持久化；修复 `drs.reset()` 后画布尺寸不同步的缺陷。
  - **满帧修订**：大厅序幕改为「静态世界一次烘焙 + 每帧 1:1 像素直贴」（并固定取黑水牧场底图/陈设，修复读档进基地后回大厅烘焙取错底图的问题）；徽记光晕去掉 `filter:drop-shadow`、标题故障重影改为定时闪现；大厅场景加 `pixelBudget`；DRS 增加掉帧判据、进场 12 帧预热与上调指数退避（连降后需要更多连续快窗口才回升），修复负载抖动时过度降档。
  - **桥下通航**：移除望潮大桥桥体的整块实心拦截，南海带 / 港池 / 外海 / 望潮岛南滩的船都可以从桥下穿过（港区两侧石护栏照常挡船）；船进入桥面投影范围时由桥面遮挡层（离屏烘焙的桥面贴图按船体裁剪绘制）盖住船身与尾流，船头船尾进出时露出/隐藏自然，镜头与底图无接缝。
  - **WebGL 着色器加固（移动 GPU 兼容）**：片元着色器里 `smoothstep(edge0 > edge1)` 反序调用改为 `1.0 - smoothstep(...)`，滚动亮带的 `pow(负底数, 2.0)` 改为 `bd * bd`——GLSL ES 规定这两种写法结果未定义，部分手机 GPU 会算出 NaN/整条亮带发黑；改后桌面与手机 WebGL 渲染结果一致（Canvas2D 后端不受影响）。
- **v1.1.1**：LVEngine 新增场景级渲染缩放 `renderScale`（大厅序幕 0.75×，切场景自动恢复 1.0×）；短宽屏断点放宽到高度 ≤ 800px、大厅菜单可纵向滚动，修复 1600×720 等横屏下章节选择/说明文字被裁切。
- **v1.1.0**（versionCode 2）：Android 壳改为加载 GitHub Pages 线上页面 + 断网回退离线版；网页端接入自研引擎 **LVEngine**（固定时间步循环 / 场景管理 / 双后端合成渲染器 / 性能剖析器）。
- **v1.0.0**（versionCode 1）：首个 Android APK 版本（完全离线壳），对应网页版「望潮大桥从基地港区直接起桥 + 桥面加宽」。