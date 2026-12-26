# 贡献指南

欢迎提交问题和改动。较大的改动请先开 Issue 说明用途，产品行为以[开发方案](docs/development-plan.md)为准。

## 准备环境

- Apple 芯片的 Mac，macOS 14 或更新版本
- Xcode 命令行工具：`xcode-select --install`
- Rust 1.88 或更新版本
- Node.js 24 或更新版本，pnpm 版本见 `package.json` 的 `packageManager`

```bash
pnpm install --frozen-lockfile
```

## 目录

| 位置 | 内容 |
|---|---|
| `crates/vncue-core` | 设备识别、选路、菜单内容和状态处理。纯 Rust，不碰网络和系统接口 |
| `crates/vncue-macos` | Bonjour、网络接口、探测、通知、登录项等系统调用 |
| `crates/vncue-cli` | 终端命令 `vncue` |
| `src-tauri` | 应用入口：托盘、窗口、偏好文件、本机套接字、更新 |
| `src` | React 管理窗口，使用 Tailwind CSS、shadcn/ui 和 Vite |
| `npm` | npm 包的入口、构建和测试脚本 |
| `site` | 官网，以及应用图标和 README 动图的生成脚本，见 [site/README.md](site/README.md) |

改行为时先改 `vncue-core`。菜单、窗口和命令行都读取它算出的同一份结果，界面里不要再判断一次能不能连接。

## 运行

只看界面时用示例数据，不需要另一台 Mac：

```bash
pnpm dev
```

然后打开 `http://localhost:1420/?scene=wired`。其他场景见 `src/dev/demo.ts`。

运行完整应用：

```bash
pnpm tauri dev
```

调试构建支持两个环境变量：`VNCUE_HOME` 指定偏好目录，避免动到正式数据；`VNCUE_ALLOW_SELF=1` 允许把本机当作目标，没有第二台 Mac 时也能走一遍流程。安装包里没有这两个入口。

## 提交前检查

```bash
cargo fmt --all --check
```

```bash
cargo clippy --workspace --all-targets --locked -- -D warnings
```

```bash
cargo test --workspace --locked
```

```bash
pnpm test
```

```bash
pnpm build
```

- 改了 Rust 与前端之间的消息后，重新生成类型：`UPDATE_CONTRACT=1 cargo test -p vncue-core contract`。
- 改了依赖后，更新许可清单：`pnpm licenses`。
- 改了选路或自动打开的规则，要在 `crates/vncue-core/src/engine_tests.rs` 里补一段事件回放。
- 文案要同时有中文和英文。

窗口的打开、关闭和越权命令由自检覆盖。它在真实窗口里运行，需要偏好目录里至少有一台设备：

```bash
pnpm tauri build --debug --no-bundle --features selftest
```

```bash
VNCUE_HOME=/path/to/test-home VNCUE_ALLOW_SELF=1 VNCUE_SELFTEST=/path/to/output target/debug/vncue-app --background
```

结果在输出目录的 `result.txt`，旁边是各页面的截图。

## 构建安装包

```bash
pnpm package
```

产物是 `target/release/bundle/macos/VNCue.app` 和 `target/release/bundle/dmg/` 里的安装镜像。再核对一遍内容：

```bash
node scripts/check-bundle.mjs
```

默认使用临时签名，只适合自己使用。正式分发需要：

| 用途 | 环境变量 |
|---|---|
| Developer ID 签名 | `APPLE_SIGNING_IDENTITY`，在 CI 中另需 `APPLE_CERTIFICATE`、`APPLE_CERTIFICATE_PASSWORD` |
| 公证 | `APPLE_ID`、`APPLE_PASSWORD`、`APPLE_TEAM_ID` |
| 更新包签名 | `TAURI_SIGNING_PRIVATE_KEY`、`TAURI_SIGNING_PRIVATE_KEY_PASSWORD` |
| 应用内更新 | `VNCUE_UPDATE_URL`（HTTPS 的更新清单地址）、`VNCUE_UPDATE_PUBKEY` |

后两行没有配置时，“关于”里只提供手动下载。更新签名密钥与苹果证书分开保管，不要提交到仓库。

## 发布到 npm

同一个版本号在 npm 上只能使用一次。先更新 `package.json` 和 `Cargo.toml` 里的版本号与变更日志，再构建并核对安装包，然后：

```bash
pnpm package:npm
```

```bash
node npm/test.mjs --launch
```

测试在临时目录里走一遍安装、打开、更新和移除，不访问 npm。发布前需要 `npm login`：

```bash
npm publish ./target/npm/vncue --access public
```

## 示例和截图

代码、测试、文档和截图里只用虚构的设备名和地址，例如 `mac-mini.local`。提交前检查诊断文件里有没有自己的设备信息。
