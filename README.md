# 局域网提审、审核与交付工具

面向普通用户的局域网提审工具：创作者在电脑上选择内容并提交审核，审核者在手机或笔记本浏览器里直接预览、评论、给出结论，审核通过后创作者把**被批准的那个版本**正式交付到另一台电脑。

三台设备只需要在同一个局域网内，不依赖公网服务、第三方账号或付费接口。

## 组成

| 组件 | 位置 | 说明 |
|---|---|---|
| 独立服务端 | `crates/server` | Rust（axum + SQLite）。提供创作者管理接口、审核端接口、文件分段预览、实时事件、局域网发现与交付引擎。可独立运行（`review-server`），也可被桌面端内嵌启动。 |
| 接收端服务 | `crates/receiver-core` | Rust。负责被发现、配对审批、接收文件并逐个校验。`receiver-service` 是它的无界面版本。 |
| 创作者桌面端 | `apps/creator` | Tauri 外壳：内嵌启动服务端，提供原生文件选择与“打开文件夹”。 |
| 接收电脑桌面端 | `apps/receiver` | Tauri 外壳：内嵌启动接收服务，普通用户双击即可使用。 |
| 前端 | `web` | TypeScript + React + Vite。三个页面：创作者工作台、手机审核页、接收端。共用一套“柔和界面风”设计变量。 |

前后端分离：前端只通过 HTTP（REST + SSE）与服务端通信；桌面外壳只负责窗口、原生对话框和进程内启动服务。

```
创作者电脑                                   接收电脑
┌──────────────────────────┐               ┌─────────────────────────┐
│ 创作者桌面端 (Tauri)      │               │ 接收端桌面端 (Tauri)     │
│  └ 前端 TS ──HTTP──▶ 服务端│── 分块传输 ──▶│  └ 接收服务 ──▶ 保存目录 │
│     快照 / 版本 / 评论     │   (校验 sha256)│                         │
└──────────┬───────────────┘               └─────────────────────────┘
           │ 局域网 HTTP
           ▼
   手机 / 笔记本浏览器（审核端）
```

## 快速开始（开发与构建）

需要：Rust 工具链、Node.js 20+。构建 Tauri 安装包还需要 Tauri CLI（`cargo install tauri-cli --locked`）。

```bash
# 1. 构建前端（桌面端会在编译时把前端打包进可执行文件）
cd web
npm install
npm run build
cd ..

# 2. 构建后端与两个桌面端
cargo build --release

# 3. 启动
./target/release/glx-review-creator     # 创作者电脑
./target/release/glx-review-receiver    # 接收电脑（笔记本）
```

可选的独立进程：

```bash
./target/release/review-server --port 8787          # 独立服务端
./target/release/receiver-service --auto-approve    # 无界面接收端
```

## 端口

| 用途 | 默认端口 |
|---|---|
| 创作者服务端（HTTP） | 8787（被占用时自动顺延） |
| 接收端服务（HTTP） | 8788（被占用时自动顺延） |
| 局域网发现（UDP 广播） | 8789 |

如果设备之间互相访问不到，请在本机防火墙中允许程序访问“专用网络”。

## 数据保存位置

- 工作区内的隐藏文件夹 `.glx-review/`：项目与版本数据库、每次提审的版本快照。
- 创作者程序配置：Windows `%APPDATA%\glx-review\`，macOS `~/Library/Application Support/glx-review/`。
- 接收端配置与交付记录：Windows `%APPDATA%\glx-review-receiver\`，默认保存目录为 `文档/提审接收/`。

程序重启后，工作区、项目、版本、设备、评论、审核结果与交付记录都会保留。

## 已完成的功能

**内容与版本**

- 选择工作区、浏览文件夹、创建项目；同名文件夹时给出“使用已有项目 / 返回修改名称”的明确选择，不会静默覆盖。
- 提审时把文件复制成不可变快照并计算 sha256；之后修改工作文件不会影响已提交版本。
- 每次提审生成一个版本号（V01、V02…），旧版本完整保留，可随时回看。

**审核**

- 手机/笔记本浏览器扫码或输入配对码加入；未经创作者授权的设备看不到任何任务与文件。
- 浏览器内直接预览图片、视频、音频、PDF、文本、表格；视频评论带时间码，点击可跳转到对应位置。
- 给出“通过 / 需要修改”结论，结论精确到具体版本的具体文件。

**交付**

- 未通过审核的版本不能交付；交付前再次校验快照哈希，交付内容与被批准版本逐字节一致。
- 局域网自动发现接收电脑，配对需接收端人工确认；可随时撤销授权，撤销后立即失效。
- 分块传输、逐个文件校验、断点续传；中断、离线、文件被改动、磁盘空间不足都会如实报错，不会假装成功。

**记录与界面**

- 项目、版本、设备授权、评论、审核结果、交付记录全部落盘，重启后保留。
- 三个界面共用一套“柔和界面风”设计变量；按钮、卡片、输入框、模态框、提示条、加载态、空状态、键盘操作与“减少动态效果”均有实现与自动化断言。

## 测试

```bash
cargo test --workspace          # 后端：4 个端到端流程 + 8 个单元测试
cd web && npx playwright test   # 浏览器：28 个用例（完整流程 / 接收端 / 界面元素与动效）
```

当前结果：后端 12 / 12 通过，浏览器 28 / 28 通过，类型检查与生产构建通过。测试范围、覆盖缺口与尚未验证的部分见 [docs/测试报告.md](docs/测试报告.md)。

## 桌面与 Android 安装包

在 Windows 主机安装 Rust、Node.js 和 Tauri CLI 后，可从 `web` 目录生成创作者端与接收端的 MSI、NSIS 安装包：

```bash
cd web
npm ci
npm run package:creator:windows
npm run package:receiver:windows
```

Windows 安装包会携带 WebView2 离线安装器。安装时不需要从公网下载 WebView2，但安装包体积会增加。

Android 构建需要 JDK 21、Android SDK 37.0、build-tools 37.0.0、NDK 29.0.13846066 和 Rust Android targets（`aarch64-linux-android`、`armv7-linux-androideabi`、`i686-linux-android`、`x86_64-linux-android`）。构建前需设置 `JAVA_HOME`、`ANDROID_HOME` 和 `NDK_HOME`。首次构建前，在 `web` 目录执行：

```bash
npm ci
npm run android:init:creator
npm run android:init:receiver
npm run package:creator:android
npm run package:receiver:android
```

Android 命令会生成可安装的调试 APK。Windows 与 Android 的完整打包也可通过 GitHub Actions 的 `Package` 手动工作流执行并下载构建产物。

macOS 与 iOS 打包和真机验证暂列待办；目前没有可验证的 macOS 主机。

## 文档

- [使用说明](docs/使用说明.md)：面向普通用户的操作步骤。
- [测试报告](docs/测试报告.md)：实际执行的测试、覆盖矩阵与未验证项。
- [开发计划](docs/开发计划.md)：当前进度、后续开发与拓展计划（CI 流水线、本地化等）。
- [界面设计参考](design/ui/design.md)、[项目需求](design/docs/项目需求.md)。
