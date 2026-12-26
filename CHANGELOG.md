# 变更日志

格式参照 [Keep a Changelog](https://keepachangelog.com/zh-CN/1.1.0/)，版本号遵循[语义化版本](https://semver.org/lang/zh-CN/)。

## [未发布]

## [0.1.0] - 2026-12-26

### 新增

- 菜单栏常驻应用：发现附近的 Mac，按设备名打开屏幕共享、SSH 终端和共享文件夹。
- 自动选路：数据线直连、其他有线、Wi-Fi、Tailscale，支持仅限有线和单次改用其他线路。
- 菜单栏图标的七种状态与动画，以及带一个按钮的通知。
- 按需打开的管理窗口：设备、诊断、设置和关于，支持深浅色、中文和英文。
- 插线时自动打开屏幕共享，需先核对 SSH 指纹。
- 终端命令 `vncue`。
- 新的应用图标，由官网同一套 3D 模型渲染。
- 用 npm 安装：`npm install -g @cong_wa/vncue`，再运行 `vncue`。

### 变更

- 许可证由 MIT 改为 PolyForm Noncommercial 1.0.0，仅限非商业用途。
