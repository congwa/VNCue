# Troubleshooting

[简体中文](../troubleshooting.md)

## macOS says it cannot open VNCue

VNCue is not notarized by Apple. This normally doesn’t happen with the npm version. If you used a disk image and trust its source, open System Settings › Privacy & Security, find VNCue near the bottom and click Open Anyway.

## The other Mac is not found

1. On the other Mac, check that Screen Sharing is on in System Settings › General › Sharing, and that it is awake.
2. On this Mac, check that VNCue is on in System Settings › Privacy & Security › Local Network.
3. Both Macs must be on the same network or joined by a cable. Guest networks often block devices from reaching each other.
4. If it still does not appear, add it by host name, for example `mac-mini.local`.

## A cable is connected but Wi-Fi is used

- A new link needs a moment to get an address. The dots in the icon light up while VNCue waits.
- An open session does not change route by itself. Choose Switch to Wired to close the current window and open it again over the cable.
- If Diagnostics shows no cable, try one that carries data. Some cables only charge.
- After sleep, a cable that stayed plugged in needs a few seconds to be recognized again. If Diagnostics still shows no cable after half a minute, search again. If that does not help, unplug the cable and plug it back in.
- When the wait runs out, you can keep waiting or use Wi-Fi. Change the time in Settings › Advanced.

## Screen Sharing does not open

| What you see | What to do |
|---|---|
| Screen Sharing is off on the other Mac | Turn it on in that Mac's Sharing settings and try again |
| It connects but login fails | Check the account, and that it is listed under Allow access for |
| High performance is unavailable | Use standard mode. High performance allows one session at a time and needs UDP 5900–5902 |

You can also copy the address, press <kbd>⌘K</kbd> in Finder and paste it there.

## SSH says the host identity changed

This happens after a reinstall or a new computer. Check the fingerprint on the other Mac itself before you change `known_hosts`. VNCue never edits it for you.

The fingerprint saved in VNCue will not match either, and the Mac's page says the SSH fingerprint changed. Click Verify Fingerprint… and confirm the new one to connect again.

## Nothing opens when I plug in

All of these must be true: the Mac is paired, Open when plugged in is on for it, your screen is unlocked and no session is active. Starting VNCue, waking the Mac or closing the window yourself does not count as plugging in.

If VNCue says the fingerprint couldn't be verified, check that Remote Login is on in the other Mac's Sharing settings. You can still click Open in the notification to connect yourself.

## The tunnel does not connect

| Message | What to do |
|---|---|
| Remote Login is off on both Macs | Turn it on for either one in System Settings › General › Sharing |
| The pairing is no longer valid | The other Mac was unpaired or its authorization was removed. Click Pair Again |
| The other Mac's host key has changed | It was reinstalled or replaced. Pair again only if you are sure it's the same Mac |
| The VNCue versions aren't compatible | Update both Macs |
| Signed in, but the tunnel didn't connect | Check that Remote Login allows this account and that only you can write to `~/.ssh` on the other Mac |
| Couldn't sign in, asks for the user name on that Mac | Run `whoami` in Terminal on the other Mac, enter the result and click Continue |
| That account isn't logged in to the desktop | Log in to the desktop on the other Mac, then pair. VNCue runs in the desktop session |

If a dev server is not listed, check that it is running and that Web dev servers is on under More on the other Mac. If it was not recognized, turn it on under Other ports there.

When you open SSH through the tunnel, Terminal asks about the fingerprint again, because the address is now `127.0.0.1`.

## Dragged files aren't sent

| Message | What to do |
|---|---|
| Pair First, Then Send | Click Pair on the card. The files you dragged are sent once pairing is done |
| The other Mac isn't connected | See The tunnel does not connect above |
| The other Mac isn't accepting files | On that Mac, turn on Send files here under More, or update its VNCue |
| Can't Write to Downloads | On the other Mac, allow VNCue to use Downloads in System Settings › Privacy & Security › Files & Folders |
| Can't Read a File | Check that VNCue on this Mac can open the file. Download files that exist only in the cloud first |

Only files and folders from Finder are accepted. Save items from Mail or Photos to Finder first.

## The shortcut does nothing

Another app may be using it. Choose a different one in Settings.

## `vncue` is not found or does not respond

- Not found: install it again in Settings › Advanced. If it is in `~/.local/bin`, add that folder to your `PATH`.
- Exit code 3: open VNCue and try again.

## Report a problem

Export diagnostics from the Diagnostics page. Device names and full addresses are hidden by default. Attach the file to an [issue](https://github.com/congwa/VNCue/issues) with your macOS version and how the Macs are connected.
