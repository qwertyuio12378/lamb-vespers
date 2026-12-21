# 血羔晚祷 · LAMB VESPERS

复古邪典（cult）俯视角射击小游戏 —— 单文件 HTML5 游戏 + 原生 Android APK。

- 🎮 **在线试玩（GitHub Pages）**：<https://qwertyuio12378.github.io/lamb-vespers/>
- 📱 **安卓 APK 下载**：[`apk/lamb-vespers-v1.0.0.apk`](apk/lamb-vespers-v1.0.0.apk)（约 0.6 MB，也可在 [Releases](../../releases) 页面下载）

![icon](android/design/icon-512.png)

## 游戏内容

- 第一章「黑水牧场」→ 第二章「圣乳工坊」→ 第三章「破晓渡口」→ 第四章「霓虹都会」，通关后进入「破晓基地」自由探索模式
- 变异的羊群各怀意识、行动不可预测；多形态精英羊 + 章节 Boss
- 手枪 / 霰弹 / 冲锋枪 / 步枪（含 95 式突击步枪）等多武器、自动换弹、武器列表与图标、食物补给、任务系统
- 破晓基地：围墙与墙顶步道、可升级设施、悬赏栏任务、驾驶汽车/船只；地图外环荒野（北岭采石场 / 盐风风车岭 / 落日镇 / 沉船海岸）+ 望潮大桥 + 望潮岛
- 设置：画质 / 帧率 / 自定义键位；辅助悬浮窗：无敌 / 无限子弹 / 直接下一段

## Android APK

| 项目 | 说明 |
| --- | --- |
| 包名 | `com.lambvespers.game` |
| 版本 | v1.0.0（versionCode 1） |
| 兼容 | Android 7.0+（minSdk 24），targetSdk 34 |
| 体积 | 约 0.6 MB |
| 签名 | `android/keystore/lamb-vespers.jks`（alias / storepass / keypass 均为 `lambvespers`） |
| 权限 | 仅 `VIBRATE`；**不申请网络权限**，游戏页面整包内嵌，完全离线可玩 |

原生部分（Java，零第三方依赖，见 [`android/app/src/main/java/com/lambvespers/game/MainActivity.java`](android/app/src/main/java/com/lambvespers/game/MainActivity.java)）：

- 单 Activity + 硬件加速 WebView 加载 `file:///android_asset/index.html`（`assets/index.html` 即仓库根目录的 `index.html`）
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

- **v1.0.0**（versionCode 1）：首个 Android APK 版本，对应网页版「望潮大桥从基地港区直接起桥 + 桥面加宽」。