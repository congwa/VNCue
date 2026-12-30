<div align="center">

<img src="docs/media/icon.png" width="112" alt="VNCue 图标：一块笑着的屏幕，左侧接着绿色的线" />

# VNCue

**macOS 菜单栏应用，用来打开另一台 Mac 的屏幕、终端和文件。**

[官网](https://congwa.github.io/VNCue/zh/) · **简体中文** · [English](README.en.md)

</div>

![演示：两台 Mac 原本走 Wi-Fi，插上数据线后改走直连；点菜单栏里的“打开屏幕共享”，笔记本上就出现了另一台 Mac 的画面](docs/media/demo.zh.gif)

## 功能

- 按设备名连接，IP 变了会自动更新。
- 屏幕共享只直连目标 Mac，优先用数据线，也可用以太网或局域网 Wi-Fi。仅限有线时不自动改走 Wi-Fi。
- [系统到期后重连](docs/guide.md#到期后重连)可在两端按设备开启。原窗口仍在前台且证据完整时只尝试一次，系统可能要求登录。

- 在同一个菜单里打开屏幕共享、SSH 终端和共享文件夹。
- 可以收藏多台 Mac。
- 两台都装 VNCue 时，可以配对成双向隧道，互相访问对方的 SSH 和开发服务，断线自动恢复。对方的网页开发服务会自动出现，点一下就打开。
- 配对后，把文件拖到菜单栏图标，通过 SSH 隧道传到对方的“下载”文件夹。断线后接着传。终端和共享文件夹仍支持 Tailscale。
- 连不上时显示原因和处理办法。

实测平均网络延迟：Wi-Fi 46 ms，数据线直连 0.5 ms。同两台 Mac，每条线路各测 8 次 ping，结果取决于你的网络。

打开屏幕共享、终端和文件夹时，另一台 Mac 不用安装 VNCue，只要打开系统的共享开关。VNCue 调用系统自带的屏幕共享、终端和访达，不需要账号，不上传数据，密码由系统应用处理。

## 安装

需要 Apple 芯片的 Mac 和 macOS 14 或更新版本。

1. 用 npm 安装，需要 Node.js 18 或更新版本：

   ```bash
   npm install -g @cong_wa/vncue
   ```

2. 把 VNCue 放进“应用程序”并打开：

   ```bash
   vncue
   ```

3. 在另一台 Mac 上打开“系统设置 › 通用 › 共享 › 屏幕共享”。
4. VNCue 打开后会直接开始查找，找到后点“打开屏幕共享”。以后点菜单栏图标就能连。

升级时运行 `npm install -g @cong_wa/vncue@latest`，再运行 `vncue`。卸载时先运行 `vncue uninstall`，再运行 `npm uninstall -g @cong_wa/vncue`。

VNCue 使用临时签名，没有经过苹果公证。也可以[自己构建](CONTRIBUTING.md#构建安装包)。

## 日常使用

点菜单栏图标，再点“打开屏幕共享”。也可以按 <kbd>⌃⌘V</kbd>，或在终端里输入：

```bash
vncue screen
```

菜单栏图标显示连接状态：实线是有线，点线是无线，三个点依次亮起是正在识别，断线闪动是连接断开。

## 文档

- [使用指南](docs/guide.md)
- [故障排查](docs/troubleshooting.md)
- [隐私说明](docs/privacy.md)
- [贡献指南](CONTRIBUTING.md)
- [变更日志](CHANGELOG.md)
- [开发方案](docs/development-plan.md)
- [两台 Mac 的验收记录](docs/acceptance.md)

## 许可

[PolyForm Noncommercial License 1.0.0](LICENSE)。源码公开，允许非商业用途的使用、修改和分发；不允许商业使用。
