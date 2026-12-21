# 血羔晚祷 · LAMB VESPERS

复古邪典（cult）俯视角射击小游戏 —— 单文件 HTML5 游戏（自研引擎 **LVEngine** 驱动）+ 原生 Android 在线壳 APK。

- 🎮 **在线试玩（GitHub Pages）**：<https://qwertyuio12378.github.io/lamb-vespers/>
- 📱 **安卓 APK 下载**：[`apk/lamb-vespers-v1.1.0.apk`](apk/lamb-vespers-v1.1.0.apk)（约 0.6 MB，也可在 [Releases](../../releases) 页面下载）
- 🔗 **APK 直链**：<https://qwertyuio12378.github.io/lamb-vespers/apk/lamb-vespers-v1.1.0.apk>

![icon](android/design/icon-512.png)

## 游戏内容

- 第一章「黑水牧场」→ 第二章「圣乳工坊」→ 第三章「破晓渡口」→ 第四章「霓虹都会」，通关后进入「破晓基地」自由探索模式
- 变异的羊群各怀意识、行动不可预测；多形态精英羊 + 章节 Boss
- 手枪 / 霰弹 / 冲锋枪 / 步枪（含 95 式突击步枪）等多武器、自动换弹、武器列表与图标、食物补给、任务系统
- 破晓基地：围墙与墙顶步道、可升级设施、悬赏栏任务、驾驶汽车/船只；地图外环荒野（北岭采石场 / 盐风风车岭 / 落日镇 / 沉船海岸）+ 望潮大桥 + 望潮岛
- 设置：画质 / 帧率 / 自定义键位；辅助悬浮窗：无敌 / 无限子弹 / 直接下一段

## 自研引擎 LVEngine（`src/engine.js`，构建后内嵌于 `index.html` 顶部）

游戏主循环不再直接跑在 `requestAnimationFrame` 上，而是由 **LVEngine** 接管成帧：

| 子系统 | 说明 |
| --- | --- |
| Kernel | 模块注册表（`LVEngine.define/get`）、事件总线（`on/off/emit`，场景切换会广播 `scene:change`）、健康自检 `LVEngine.selftest()`、全局单例 `window.LVEngine`（v1.1.1） |
| Time / Loop | 固定时间步 **1/60 s**（每帧最多 4 个逻辑子步，追不上就丢弃积压防止螺旋卡顿）+ 引擎级帧率上限**截止时刻累加器**（45 / 120 这类非整除上限也能贴合平均帧率）+ 切后台回前台自动重同步时钟；逻辑、渲染、合成三阶段分别计时 |
| Scenes | 场景管理器：`attract`（大厅/序幕）、`chapter`、`base`、`road`、`interior`、`paused`、`boat`（晨星号离港）、`evac3d`（第一人称撤离）、`dead`、`over`，随游戏状态自动同步并触发 enter/exit 事件；**场景级内部分辨率 `renderScale`**（如大厅序幕 0.75×，切场景自动触发 `resizeView()` 并恢复） |
| Renderer | 双后端合成器，`auto` 自动选择：**WebGL 后端**（`#lvStage` 整屏片元着色器：色散 / 扫描线 / 滚动亮带 / 动态胶片颗粒 / 划痕 / 暗角 / S 形调色 / 受伤红屏 / 酸液绿屏，`texSubImage2D` 纹理复用上传）；**Canvas2D 后端**（预烘焙离屏后期层按设备像素 1:1 直贴 + 双噪声帧交替，替掉原来 4 层 DOM `mix-blend-mode` 混合特效，检测到 SwiftShader 等软件渲染或 WebGL 不可用时自动选用）；撤离过场的“只留扫描线”后期由场景管理器 `scanOnly` 驱动 |
| Profiler | update / render / present 分阶段 EMA 耗时、FPS、当前场景缩放（`sceneScale`）；`LVEngine.profiler.overlay(true)` 或 `LV_DEBUG.engineOverlay()` 打开性能浮层；`LV_DEBUG.engine()` 查看快照 |
| Pool | 通用对象池（`acquire/release/stats`） |

引擎设置（已接入设置面板左列「引擎」栏，写入本地存档）：

- **渲染后端**：`自动`（按设备探测）/ `WebGL` / `Canvas2D` 三选一
- **性能浮层**：开 / 关（顶部实时显示 FPS、update / render / present 分阶段耗时、子步数、场景、dpr）
- 下方实时显示引擎版本、当前后端（含 GL 渲染器字符串）、固定步长、本场景内部分辨率缩放与当前场景

调试：`LV_DEBUG.engine()` 引擎快照，`LV_DEBUG.engineSelftest()` 健康自检，`LV_DEBUG.setBackend('gl'|'2d'|'auto')` 强制切换渲染后端，`LV_DEBUG.engineScenes()` 查看场景。

> 实测（无 GPU 的 headless SwiftShader 环境，1440×900，同机新旧两版对照，仅供参考）：大厅序幕 22.4 → 47.6 fps（大厅场景级 0.75× 渲染缩放，文字/菜单为 DOM 矢量不受影响），基地 33.2 → 48.4 fps（旧版会自动降分辨率到 0.87×，新版保持 1.0×），章节战斗 37.6 → 60.4 fps（旧版降到 0.74×，新版 1.0×）；在带硬件 GPU 的设备上 `auto` 会自动启用 WebGL 后处理后端。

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

- **v1.1.1**：LVEngine 新增场景级渲染缩放 `renderScale`（大厅序幕 0.75×，切场景自动恢复 1.0×）；短宽屏断点放宽到高度 ≤ 800px、大厅菜单可纵向滚动，修复 1600×720 等横屏下章节选择/说明文字被裁切。
- **v1.1.0**（versionCode 2）：Android 壳改为加载 GitHub Pages 线上页面 + 断网回退离线版；网页端接入自研引擎 **LVEngine**（固定时间步循环 / 场景管理 / 双后端合成渲染器 / 性能剖析器）。
- **v1.0.0**（versionCode 1）：首个 Android APK 版本（完全离线壳），对应网页版「望潮大桥从基地港区直接起桥 + 桥面加宽」。