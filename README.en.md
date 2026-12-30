<div align="center">

<img src="docs/media/icon.png" width="112" alt="VNCue icon: a smiling screen with a green cable plugged in on the left" />

# VNCue

**A macOS menu bar app that opens the screen, terminal and files of another Mac.**

[Website](https://congwa.github.io/VNCue/) · [简体中文](README.md) · **English**

</div>

![Demo: two Macs start on Wi-Fi and switch to a direct link when a cable is plugged in. Choosing Open Screen Sharing in the menu bar shows the other Mac on the laptop](docs/media/demo.en.gif)

## Features

- Connects by device name and updates the IP address when it changes.
- Screen Sharing goes directly to the other Mac over a data cable, Ethernet or local Wi-Fi. Wired Only prevents automatic fallback to Wi-Fi.
- [Reconnect on expiry](docs/en/guide.md#reconnect-on-expiry) is opt-in on both Macs. VNCue can try once while Screen Sharing is active. macOS may ask you to sign in again.

- Opens Screen Sharing, an SSH terminal and shared folders from one menu.
- Saves several Macs.
- With VNCue on both Macs, pairs them with a two-way tunnel so each can reach the other's SSH and development services. It reconnects by itself. Web dev servers on the other Mac show up automatically, one click away.
- Once paired, drag files onto the menu bar icon to send them over SSH to the other Mac’s Downloads. Interrupted transfers resume. Terminal and shared folders also support Tailscale.
- Shows the reason and what to do when a connection fails.

Measured average network latency: 46 ms over Wi-Fi, 0.5 ms over a direct cable. Same two Macs, 8 pings per route. Results depend on your network.

To open Screen Sharing, a terminal or shared folders, the other Mac doesn't need VNCue, only its sharing switches turned on. VNCue uses the built-in Screen Sharing, Terminal and Finder. No account is required, no data is uploaded, and system apps handle passwords.

## Install

Requires a Mac with Apple silicon and macOS 14 or later.

1. Install with npm. Node.js 18 or later is required:

   ```bash
   npm install -g @cong_wa/vncue
   ```

2. Put VNCue in Applications and open it:

   ```bash
   vncue
   ```

3. On the other Mac, turn on System Settings › General › Sharing › Screen Sharing.
4. VNCue starts searching as soon as it opens. Click Open Screen Sharing when it finds your Mac. After that, connect from the menu bar icon.

To upgrade, run `npm install -g @cong_wa/vncue@latest`, then `vncue`. To uninstall, run `vncue uninstall`, then `npm uninstall -g @cong_wa/vncue`.

VNCue is ad-hoc signed and not notarized by Apple. You can also [build it yourself](CONTRIBUTING.md#构建安装包).

## Everyday use

Click the menu bar icon, then Open Screen Sharing. You can also press <kbd>⌃⌘V</kbd>, or type this in Terminal:

```bash
vncue screen
```

The menu bar icon shows the connection: a solid line is wired, dots are wireless, dots lighting up in turn mean VNCue is identifying the link, and a blinking broken line means it disconnected.

## Documentation

- [User guide](docs/en/guide.md)
- [Troubleshooting](docs/en/troubleshooting.md)
- [Privacy](docs/en/privacy.md)
- [Contributing](CONTRIBUTING.md) (Chinese)
- [Changelog](CHANGELOG.md) (Chinese)

## License

[PolyForm Noncommercial License 1.0.0](LICENSE). The source is publicly available and may be used, modified and distributed for noncommercial purposes. Commercial use is not permitted.
