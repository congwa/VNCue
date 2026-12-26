# VNCue

[简体中文](README.md)

Connect to your other Mac with one click in the menu bar.

- **Connect by name.** No IP addresses to remember. VNCue keeps up when cables, ports or networks change.
- **Cable first.** Plug in a cable and new connections go direct. Unplug it and they use Wi-Fi. Tailscale works when you are away.
- **Built on what macOS has.** It opens Apple's Screen Sharing, Terminal and Finder. Nothing to install on the other Mac.
- **The icon is the status.** A solid line means wired, dots mean wireless, and dots lighting up in turn mean VNCue is identifying the link.

Requires a Mac with Apple silicon and macOS 14 or later.

## Install

1. Download the disk image from [Releases](https://github.com/congwa/VNCue/releases) and drag VNCue to Applications. If nothing has been released yet, you can [build it yourself](CONTRIBUTING.md#构建安装包).
2. On the other Mac, turn on System Settings › General › Sharing › Screen Sharing.
3. Open VNCue and choose Find a Mac from the menu bar icon.

macOS blocks builds that Apple has not notarized the first time you open them. See [Troubleshooting](docs/en/troubleshooting.md#macos-says-it-cannot-open-vncue).

## Everyday use

Click the menu bar icon, then Open Screen Sharing. You can also press <kbd>⌃⌘V</kbd>, or type this in Terminal:

```bash
vncue screen
```

## Documentation

- [User guide](docs/en/guide.md)
- [Troubleshooting](docs/en/troubleshooting.md)
- [Privacy](docs/en/privacy.md)
- [Contributing](CONTRIBUTING.md) (Chinese)
- [Changelog](CHANGELOG.md) (Chinese)

## License

[MIT](LICENSE)
