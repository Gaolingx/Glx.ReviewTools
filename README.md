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

需要：Rust 工具链、Node.js 20+。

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

## 测试

```bash
cargo test --workspace          # 后端端到端测试（真实启动服务端与接收端）
cd web && npx playwright test   # 浏览器端到端测试（创作者 + 手机视口审核端 + 接收端）
```

测试结果与尚未验证的部分见 [docs/测试报告.md](docs/测试报告.md)。

## 文档

- [使用说明](docs/使用说明.md)：面向普通用户的操作步骤。
- [测试报告](docs/测试报告.md)：实际执行的测试、结果与未验证项。
- [界面设计参考](design/ui/design.md)、[项目需求](design/docs/项目需求.md)。
