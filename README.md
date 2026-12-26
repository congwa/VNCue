# VNCue

[English](README.en.md)

在菜单栏点一下，就能连上你的另一台 Mac。

- **按名称连接。** 不用记 IP。换线、换接口、换网络后，地址自动更新。
- **插线优先。** 插上数据线走直连，拔掉后新的连接改走 Wi-Fi，外出时可用 Tailscale。
- **用系统自带的应用。** 打开的是苹果屏幕共享、终端和访达。对方的 Mac 上不用安装任何东西。
- **图标就是状态。** 实线是有线，点线是无线，三个点依次亮起表示正在识别。

需要 Apple 芯片的 Mac 和 macOS 14 或更新版本。

## 安装

1. 从 [Releases](https://github.com/congwa/VNCue/releases) 下载安装镜像，把 VNCue 拖到“应用程序”。如果还没有发布版本，可以[自己构建](CONTRIBUTING.md#构建安装包)。
2. 在另一台 Mac 上打开“系统设置 › 通用 › 共享 › 屏幕共享”。
3. 打开 VNCue，点菜单栏图标里的“查找 Mac”。

没有经过苹果公证的版本，首次打开会被系统拦下。处理办法见[故障排查](docs/troubleshooting.md#系统提示无法打开-vncue)。

## 日常使用

点菜单栏图标，再点“打开屏幕共享”。也可以按 <kbd>⌃⌘V</kbd>，或在终端里输入：

```bash
vncue screen
```

## 文档

- [使用指南](docs/guide.md)
- [故障排查](docs/troubleshooting.md)
- [隐私说明](docs/privacy.md)
- [贡献指南](CONTRIBUTING.md)
- [变更日志](CHANGELOG.md)
- [开发方案](docs/development-plan.md)
- [两台 Mac 的验收记录](docs/acceptance.md)

## 许可

[MIT](LICENSE)
