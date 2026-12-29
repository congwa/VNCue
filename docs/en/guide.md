# User guide

[简体中文](../guide.md)

Device names and addresses here are examples.

## First run

1. On the other Mac, open System Settings › General › Sharing and turn on **Screen Sharing**. Turn on **Remote Login** and **File Sharing** too if you need Terminal or files.
2. Click the VNCue icon in the menu bar and choose Find a Mac. When macOS asks about the local network, choose Allow.
3. If VNCue finds one Mac, click **Use This Mac**. If it finds several, tick the ones you want. The star marks the default Mac.

The first time you connect, enter the other Mac's account and password in Screen Sharing. VNCue never handles passwords.

## Menu bar

With one saved Mac, the first menu item is the most useful thing to do now, such as opening Screen Sharing, switching to the cable or searching again. Search Again looks through the network once more and takes about 3 seconds. With two or more, the menu lists your Macs. Click one to open it.

| Icon | Meaning |
|---|---|
| Solid line with a moving dot | Wired |
| Three dots moving in a wave | Wireless |
| Dots lighting up in turn | Identifying the link |
| Blinking display | Opening |
| Blinking broken line | Disconnected |
| Dimmed, no line | Offline |
| Blinking exclamation mark | Needs attention |

The icon is always moving. It stays still when Reduce Motion is on in macOS. You can also turn off the animation in Settings › Advanced.

## Routes

VNCue picks a route for you: direct cable first, then other wired networks, Wi-Fi and Tailscale.

- **Cable only**: choose Wired Only under More › Route on the Mac's page. VNCue then never falls back to Wi-Fi by itself. Use Wi-Fi This Time in the menu allows it once.
- **Just plugged in**: choose Open When Connected. It applies once.
- **Open on every plug-in**: turn on Open when plugged in on the Mac's page. Verify the SSH fingerprint first. Without it, VNCue only notifies you. If the fingerprint can't be read, VNCue tries a few more times and then notifies you instead. Your screen must be unlocked.

An open Screen Sharing session does not change route. End it, then choose Switch to Wired.

## Verify the SSH fingerprint

The fingerprint confirms that a new address still belongs to the same Mac.

1. Open More on the Mac's page and click Verify….
2. Click Copy Command and run it in Terminal **on the other Mac itself**.
3. Click It Matches only if everything after SHA256 is identical.

If the fingerprint changes later, VNCue stops connecting and tells you. It never replaces a saved fingerprint by itself. The Mac's page shows the saved fingerprint and the one seen later, even after VNCue restarts. Click Verify Fingerprint… and follow the steps above to connect again. If that Mac was not replaced or reinstalled, don't confirm it yet. If the route that showed the new fingerprint is gone, VNCue reads it over another route and says so. If that Mac was also renamed and wasn't recognized, VNCue first asks which Mac it is.

## Tailscale

Install and sign in to Tailscale on both Macs, then choose the matching node under More › Tailscale. VNCue uses it only when no local route works.

## Two-way tunnel

Once paired, two Macs keep an encrypted SSH tunnel open between them, and each can reach the other's services. Only one of them needs Remote Login turned on for both directions to work.

### Pair

1. On the other Mac, turn on System Settings › General › Sharing › Remote Login.
2. On this Mac, click Pair… on the device page. If you can already sign in to the other Mac without a password, that's all. Otherwise Terminal opens and you enter its login password once.
3. If the other Mac doesn't have VNCue, you are asked first. If you agree, it is installed and opened for you.

You don't need to touch the other Mac, and no Apple Account is needed, but a user must be logged in to its desktop. The first time you sign in, Terminal asks whether you trust its fingerprint. A direct cable is recommended for this step.

### Use

- Tunnel in the menu lists the services the other Mac shares. You can open them or copy their addresses.
- Addresses look like `127.0.0.1:52001`. macOS assigns the port. VNCue keeps using it when possible and picks another one if it is taken.
- Remote Login, Screen Sharing and File Sharing are shared with the paired Mac once they are on in System Settings. You can turn each one off under More on the device page.
- Development services are not shared by default. Once you turn one on under More, it appears on the other Mac whenever it runs. If a different program takes the port, VNCue stops sharing it and notifies you.

Every user on the other Mac can reach what you share. Keep this in mind for development services without a password.

Screen Sharing, Terminal and shared folders still connect directly when they can. The tunnel is used only when they can't.

### Drag files to the other Mac

1. Drag files or folders from Finder onto the VNCue icon in the menu bar. A card flows out of it.
2. Slide onto the card and release. Releasing on the icon works too. If you paired several Macs, each has its own row, and the files go to the one you drop on.
3. When it's done, the other Mac shows a notification and the files are in its Downloads folder.

- A number is added when a name is already taken. Nothing is overwritten.
- If the connection breaks, the transfer continues from where it stopped once the tunnel is back. After a minute without a connection it stops, and you can click Try Again.
- When the card has folded away, the menu shows progress and lets you retry or cancel.
- One batch is sent at a time.
- The first time a Mac receives files, macOS may ask there whether VNCue can use Downloads. Click Allow.
- To stop receiving, turn off Receive files dragged from the other Mac under More on the device page.

Both Macs need a version with this feature.

### When the other Mac's address or name changes

You don't need to do anything. VNCue uses the new IP address and still recognizes a renamed Mac, keeping its settings and pairing. If you added a Mac by IP address, VNCue learns its host name after pairing.

While disconnected, VNCue recognizes a Mac by its SSH host key, so at least one of the two needs Remote Login turned on. A Mac that isn't paired but whose SSH fingerprint you verified is recognized too, if it has Remote Login turned on. Otherwise, you choose which Mac it is once after a rename.

### Unpair

Click Unpair… under More. The keys made for the pairing are deleted on both Macs. Your own SSH access isn't affected.

## Diagnostics

The diagram shows the wired, Wi-Fi and Tailscale routes. The chart shows latency over the last minute. Interfaces, addresses and ports are under Details. Latency is the time to open a TCP connection, not the delay of the picture.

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
| `vncue tunnel --json` | The same, for scripts |
| `vncue screen --wired` | Use wired connections only |
| `vncue ssh --address` | Print the address without connecting |

When two Macs share a name, the host name is added, for example `Studio (mac-mini.local)`. You can also use the host name directly: `vncue screen mac-mini.local`.

Exit codes: 0 success, 1 failure, 2 wrong usage or a name that matches several Macs, 3 VNCue did not respond. 0 means the request was handed to the system app, not that you are logged in.

## Update

Builds without an update source are updated by hand: quit VNCue, replace the old copy in Applications and open it again. Saved Macs and settings are kept.

Builds with an update source have Check for Updates in About. VNCue goes online only when you click it, and it does not install updates with a wrong signature.

## Uninstall

1. Turn off Open at login in Settings.
2. Quit VNCue from the More menu and move it from Applications to the Trash.
3. If you installed the command, delete `/usr/local/bin/vncue` or `~/.local/bin/vncue`.
4. To remove your saved Macs as well, delete these folders:
   - `~/Library/Application Support/io.github.congwa.vncue`
   - `~/Library/Caches/io.github.congwa.vncue`
   - `~/Library/WebKit/io.github.congwa.vncue`

Passwords that Screen Sharing saved in your keychain are not affected.
