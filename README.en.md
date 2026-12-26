<div align="center">

<img src="docs/media/icon.png" width="112" alt="VNCue icon: a smiling screen with a green cable plugged in on the left" />

# VNCue

**A macOS menu bar app that opens the screen, terminal and files of another Mac.**

[Website](https://congwa.github.io/VNCue/) · [简体中文](README.md) · **English**

</div>

![Demo: two Macs start on Wi-Fi and switch to a direct link when a cable is plugged in. Choosing Open Screen Sharing in the menu bar shows the other Mac on the laptop](docs/media/demo.en.gif)

## Features

- Connects by device name and updates the IP address when it changes.
- Uses a direct cable first when one is plugged in, and Wi-Fi when it isn't. Tailscale is also supported.
- Opens Screen Sharing, an SSH terminal and shared folders from one menu.
- Saves several Macs.
- Shows the reason and what to do when a connection fails.

Measured average network latency: 46 ms over Wi-Fi, 0.5 ms over a direct cable. Same two Macs, 8 pings per route. Results depend on your network.

The other Mac doesn't need VNCue, only its sharing switches turned on. VNCue uses the built-in Screen Sharing, Terminal and Finder. No account is required, no data is uploaded, and system apps handle passwords.

## Install

Requires a Mac with Apple silicon and macOS 14 or later.

1. Download the disk image from [Releases](https://github.com/congwa/VNCue/releases) and drag VNCue to Applications. If nothing has been released yet, you can [build it yourself](CONTRIBUTING.md#构建安装包).
2. On the other Mac, turn on System Settings › General › Sharing › Screen Sharing.
3. Open VNCue and choose Find a Mac from the menu bar icon.

macOS blocks builds that Apple has not notarized the first time you open them. See [Troubleshooting](docs/en/troubleshooting.md#macos-says-it-cannot-open-vncue).

## Everyday use

Click the menu bar icon, then Open Screen Sharing. You can also press <kbd>⌃⌘V</kbd>, or type this in Terminal:

```bash
vncue screen
```

The menu bar icon shows the connection: a solid line is wired, dots are wireless, dots lighting up in turn mean VNCue is identifying the link, and two blinks mean it disconnected.

## Documentation

- [User guide](docs/en/guide.md)
- [Troubleshooting](docs/en/troubleshooting.md)
- [Privacy](docs/en/privacy.md)
- [Contributing](CONTRIBUTING.md) (Chinese)
- [Changelog](CHANGELOG.md) (Chinese)

## License

[MIT](LICENSE)
