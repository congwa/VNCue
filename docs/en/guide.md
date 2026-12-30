# User guide

[简体中文](../guide.md)

Device names and addresses here are examples.

## First run

1. On the other Mac, open System Settings › General › Sharing and turn on **Screen Sharing**. Turn on **Remote Login** and **File Sharing** too if you need Terminal or files.
2. Open VNCue. It starts searching right away. When macOS asks about the local network, choose Allow.
3. If VNCue finds one Mac, click **Open Screen Sharing**. If it finds several, click the one you want to open.

The first time you connect, enter the other Mac's account and password in Screen Sharing. VNCue never handles passwords.

After that, connect from the menu bar icon. Once you add your first Mac, VNCue opens at login. You can turn this off in Settings. To add another Mac, choose More › Add Mac… in the menu, or click a nearby Mac in the window's sidebar.

## Menu bar

With one saved Mac, the menu offers Open, View or Restore Screen Sharing according to its connection state. With several Macs, click the one you want.

Once paired, the other Mac's running dev servers are in the menu too. Click one to open it in your browser, or hold <kbd>⌥</kbd> and click to copy its address.

| Icon | Meaning |
|---|---|
| Solid line with a moving dot | Wired |
| Three dots moving in a wave | Wireless |
| Dots lighting up in turn | Identifying the link |
| Blinking display | Opening |
| Blinking broken line | Disconnected |
| Dimmed, no line | Offline |
| Blinking exclamation mark | Needs attention |
| Display on the right filled in, with a moving pointer | Controlling another Mac. The line is the same as for wired and wireless |
| Blue background, display on the left filled in, with a moving pointer | This Mac is being controlled |

This Mac is always on the left of the icon. While you control a Mac or are being controlled, the live latency is shown next to it. To see latency all the time, turn on Always show latency in menu bar in Settings › Advanced.

The icon is always moving. It stays still when Reduce Motion is on in macOS. You can also turn off the animation in Settings › Advanced.

## Routes

Screen Sharing only connects to the other Mac directly, preferring a data cable, then Ethernet and local Wi-Fi. It never uses an SSH tunnel or Tailscale.

- **Cable only**: choose Wired Only under More › Route on the Mac's page. VNCue then never falls back to Wi-Fi by itself. Use Wi-Fi This Time in the menu allows it once.
- **Just plugged in**. Choose Open When Connected. In automatic mode the wired preference interval runs first, then direct Wi-Fi is eligible. An ordinary request waits up to 30 seconds for a usable address. Stop Waiting leaves file transfers alone. Open When Plugged In waits until a cable is ready or you cancel.
- **Open on every plug-in**: turn on Open when plugged in on the Mac's page. The switch appears once you pair and is already on. Turn it off if you don't want it. VNCue first checks that it's the same Mac. If it can't, it tries a few more times and then only notifies you. Your screen must be unlocked.

In Use means VNCue saw a TCP connection to the peer. Under the name, the menu shows the link in use and its live latency. Check login, unlock and control in Screen Sharing. Plugging in a cable leaves an existing Wi-Fi session in place.

After an interruption, choose Restore Screen Sharing once. VNCue waits for the original connection. If prompted, choose View Screen Sharing and check that Mac’s window. Only choose I Closed the Window, Reconnect after closing it yourself. VNCue checks again and leaves other windows alone.

## When this Mac is controlled

When another Mac controls this one with Screen Sharing, VNCue notifies you, the menu bar icon gets a blue background, and the top of the menu shows who it is, the link and the live latency. The other Mac doesn't need VNCue. Saved and nearby Macs are shown by name, others by address. It goes back to normal a few seconds after they disconnect.

To disconnect the other Mac, use the system's Screen Sharing icon in the menu bar.

## Settings for a Mac

Click More on the Mac's page. Changes are saved as you make them.

The user name, SSH port, shared folder and Tailscale are under Connection. You normally don't need to fill them in. Gray text shows what VNCue uses by itself: after pairing, that's the user name from pairing. If you haven't paired and the two Macs have different user names, enter the other Mac's so SSH Terminal doesn't ask. It doesn't affect signing in to Screen Sharing.

## Reconnect on expiry

In More for the same pair, turn on “Reconnect on expiry” on the viewer and “Allow this Mac to reconnect” on the host. Both default to off. Start a direct High Performance session from VNCue or enable the viewer option during an existing session. Keep both Macs unlocked, the pair connected and a single Screen Sharing session in front. See Diagnostics or the `reconnect` field in `vncue status --json`.

- `armed` means both Macs matched the connection and bidirectional UDP was observed. Elapsed time alone never triggers a reconnect.
- Only after the host confirms system expiry and the old connection is gone can VNCue verify the same direct route and open it once with both permissions. Choose Cancel while reconnecting. A request already sent to macOS cannot be recalled.
- `handedOff` means macOS accepted the request. Sign in or choose a mode in Screen Sharing if prompted. TCP, bidirectional UDP and a usable desktop are separate observations. VNCue requests a new app instance. The ended window stays open until you close it. macOS controls display and full-screen placement.
- With missing evidence, background use, sleep, a lock, a route change or unpairing, recover manually. Manual connections also work with a single installation.

## The SSH fingerprint changed

VNCue uses the SSH fingerprint to confirm that a new address still belongs to the same Mac. Pairing or connecting for the first time records it for you. Without pairing, the other Mac needs Remote Login turned on for this.

If the fingerprint changes, VNCue stops connecting and tells you. It never replaces a saved fingerprint by itself. The Mac's page shows the saved fingerprint and the one seen later, even after VNCue restarts.

1. Click Verify Fingerprint…, then Copy Command, and run it in Terminal **on the other Mac itself**.
2. Click It Matches only if everything after SHA256 is identical. VNCue then connects again.

If that Mac was not replaced or reinstalled, don't confirm it yet. If the route that showed the new fingerprint is gone, VNCue reads it over another route and says so. If that Mac was also renamed and wasn't recognized, VNCue first asks which Mac it is.

## Tailscale

For Terminal and shared folders you can sign in to Tailscale on both Macs using the same account. VNCue matches the name and uses this route when local routes are unavailable.

VNCue won't guess when names are duplicated, don't match, or belong to another account. In that case, choose a Mac or enter an address under More › Connection › Tailscale. You can also choose Don't Use.

## Two-way tunnel

Once paired, two Macs keep an encrypted SSH tunnel open between them, and each can reach the other's services. Only one of them needs Remote Login turned on for both directions to work.

### Pair

1. On this Mac, click Pair on the device page.
2. If Remote Login is off on the other Mac, you are asked to turn it on there in System Settings › General › Sharing. Pairing then continues by itself.
3. If you can already sign in to the other Mac without a password, that's all. Otherwise Terminal opens and you enter its login password once. If signing in fails, the user names are probably different. Enter the other Mac's and continue.
4. If the other Mac doesn't have VNCue, you are asked first. If you agree, it is installed and opened for you.

Apart from Remote Login, you don't need to touch the other Mac. No Apple Account is needed, but a user must be logged in to its desktop. The first time you sign in, Terminal asks whether you trust its fingerprint. A direct cable is recommended for this step.

### Use

- The other Mac's running dev servers appear in the menu and on the device page. Click one to open it.
- Addresses look like `127.0.0.1:52001`. macOS assigns the port. VNCue keeps using it when possible and picks another one if it is taken.
- Remote Login, Screen Sharing and File Sharing are shared with the paired Mac once they are on in System Settings. You can turn each one off under More on the device page.
- Web dev servers such as Vite, Next.js and Django are shared automatically. They appear on the other Mac a few seconds after they start and disappear when they stop. To stop sharing them, turn off Web dev servers under More.
- Other ports, such as databases, are not shared by themselves. Turn them on one by one under More › Other ports, and they are shared whenever they run. If a different program takes the port, VNCue stops sharing it and notifies you.

Every user on the other Mac can reach what you share. Keep this in mind for development services without a password.

Drag-and-drop transfers use the paired SSH tunnel independently of Screen Sharing and SMB. Terminal and shared folders can use authorized tunnel entries if direct access fails. Screen Sharing has no tunnel entry.

### Drag files to the other Mac

1. Drag files or folders from Finder onto the VNCue icon in the menu bar. A card flows out of it.
2. Slide onto the card and release. Releasing on the icon works too. If you paired several Macs, each has its own row, and the files go to the one you drop on.
3. When it's done, the other Mac shows a notification and the files are in its Downloads folder.

- A number is added when a name is already taken. Nothing is overwritten.
- If the connection breaks, the transfer continues from where it stopped once the tunnel is back. After a minute without a connection it stops, and you can click Try Again.
- When the card has folded away, the menu shows progress and lets you retry or cancel.
- You can drag more while a batch is being sent. It waits in line.
- You can also drag files before pairing. Click Pair on the card. If you finish pairing within 30 minutes, the files are sent.
- The first time a Mac receives files, macOS may ask there whether VNCue can use Downloads. Click Allow.
- To stop receiving, turn off Send files here under More on the device page.

Both Macs need a version with this feature.

### When the other Mac's address or name changes

You don't need to do anything. VNCue uses the new IP address and still recognizes a renamed Mac, keeping its settings and pairing. This also works without pairing, once you have connected.

If you add a Mac by IP address, VNCue records its host name when it can find that Mac nearby, or after pairing. A Mac that is neither nearby nor paired can only be reached at that address.

While disconnected, VNCue recognizes a Mac by its SSH host key, so at least one of the two needs Remote Login turned on. A Mac that isn't paired is recognized by the SSH fingerprint recorded when you first connected. It needs Remote Login turned on both then and after the rename. Without a fingerprint, you choose which Mac it is if the names differ only by a number such as “(2)”. Otherwise, add it again.

### Unpair

Click Unpair… under More. The keys made for the pairing are deleted on both Macs. Your own SSH access isn't affected.

## Diagnostics

The diagram shows routes for the selected service. The graph measures TCP connection time over the last minute. Details lists the interface, addresses and ports. With an observed TCP connection, VNCue also checks for changes in both directions on UDP 5900–5902 for the same peer and interface. Byte counts reflect the sample interval. Missing evidence leaves media unconfirmed and does not trigger reconnection.

Exporting shows you the content first. Full addresses and device names are hidden by default.

## Command line

With the npm version, `vncue` is ready to use. Otherwise, install it in Settings › Advanced. It is linked in `/usr/local/bin`, or in `~/.local/bin` if that is not writable. The second location must be in your `PATH`.

| Command | What it does |
|---|---|
| `vncue status` | List saved Macs and their routes |
| `vncue screen studio` | Open Screen Sharing. Part of the name is enough |
| `vncue ssh` | Log in to the default Mac in Terminal |
| `vncue files` | Open shared folders in Finder |
| `vncue diagnose` | Check each service |
| `vncue tunnel` | List tunnels, shared services and their addresses |
| `vncue tunnel --json` | List entries and whether the peer accepts files |
| `vncue status --json`, `vncue diagnose --json` | Read session state and diagnostic results including UDP activity |
| `vncue screen --wired` | Use wired connections only |
| `vncue ssh --address` | Print the address without connecting |

When two Macs share a name, the host name is added, for example `Studio (mac-mini.local)`. You can also use the host name directly: `vncue screen mac-mini.local`.

Exit codes: 0 success, 1 failure, 2 wrong usage or a name that matches several Macs, 3 VNCue did not respond. 0 means the request was handed to the system app, not that you are logged in.

## Update

Builds without an update source are updated by hand: quit VNCue, replace the old copy in Applications and open it again. Saved Macs and settings are kept.

Builds with an update source check once a day and download a new version in the background. When Update to appears in the menu, click it to switch to the new version. In About, you can turn off Update automatically or check yourself. Updates with a wrong signature are never installed.

## Uninstall

1. Turn off Open at login in Settings.
2. Quit VNCue from the More menu and move it from Applications to the Trash.
3. If you installed the command, delete `/usr/local/bin/vncue` or `~/.local/bin/vncue`.
4. To remove your saved Macs as well, delete these folders:
   - `~/Library/Application Support/io.github.congwa.vncue`
   - `~/Library/Caches/io.github.congwa.vncue`
   - `~/Library/WebKit/io.github.congwa.vncue`

Passwords that Screen Sharing saved in your keychain are not affected.
