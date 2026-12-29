# VNCue

**macOS 菜单栏应用，用来打开另一台 Mac 的屏幕、终端和文件。**

**A macOS menu bar app that opens the screen, terminal and files of another Mac.** ([English below](#english))

![VNCue](https://github.com/congwa/VNCue/raw/bee9327c7e6e54d6922546089d7607a89e8b93a0/docs/media/demo.zh.gif)

```bash
npm install -g @cong_wa/vncue
vncue
```

第二条命令会把 VNCue.app 放进“应用程序”并打开。它会直接开始查找，找到后点“打开屏幕共享”，以后点菜单栏图标就能连。

另一台 Mac 不用安装 VNCue，只要打开“系统设置 › 通用 › 共享 › 屏幕共享”。

- **要求**：Apple 芯片的 Mac，macOS 14 或更新版本，Node.js 18 或更新版本。
- **升级**：`npm install -g @cong_wa/vncue@latest`，再运行 `vncue`。
- **卸载**：先运行 `vncue uninstall`，再运行 `npm uninstall -g @cong_wa/vncue`。
- **终端命令**：`vncue screen`、`vncue ssh`、`vncue files`、`vncue status`，用 `vncue --help` 查看全部。

VNCue 没有经过苹果公证，使用临时签名。源码和说明见 [GitHub](https://github.com/congwa/VNCue#readme)。

许可证为 [PolyForm Noncommercial 1.0.0](https://polyformproject.org/licenses/noncommercial/1.0.0)，仅限非商业用途。

## English

```bash
npm install -g @cong_wa/vncue
vncue
```

The second command puts VNCue.app in Applications and opens it. It starts searching right away. Click Open Screen Sharing when it finds your Mac. After that, connect from the menu bar icon.

The other Mac doesn't need VNCue. Turn on System Settings › General › Sharing › Screen Sharing there.

- **Requirements**: a Mac with Apple silicon, macOS 14 or later, Node.js 18 or later.
- **Upgrade**: `npm install -g @cong_wa/vncue@latest`, then run `vncue`.
- **Uninstall**: run `vncue uninstall`, then `npm uninstall -g @cong_wa/vncue`.
- **Terminal commands**: `vncue screen`, `vncue ssh`, `vncue files`, `vncue status`. See them all with `vncue --help`.

VNCue is ad-hoc signed and not notarized by Apple. Source and documentation are on [GitHub](https://github.com/congwa/VNCue/blob/main/README.en.md).

Licensed under [PolyForm Noncommercial 1.0.0](https://polyformproject.org/licenses/noncommercial/1.0.0), for noncommercial use only.
