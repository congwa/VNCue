# Privacy

[简体中文](../privacy.md)

VNCue has no accounts and no analytics. It uploads nothing.

## Network access

- **Local network**: finds Macs that offer Screen Sharing, Remote Login or File Sharing, and tests whether your saved Macs can be reached. It does not scan address ranges.
- **Tailscale**: if installed, VNCue asks the Tailscale app on this Mac for node status.
- **Update source**: contacted only when you click Check for Updates. Builds without an update source never contact one.

## What is stored on this Mac

Your preferences are in `~/Library/Application Support/io.github.congwa.vncue`: device names, host names, route choices, SSH user names and ports, shared folder names, fingerprints you confirmed, any different fingerprint seen and its address, Tailscale links and app settings. Only your account can read them.

Removing a Mac deletes everything saved for it.

## What VNCue does not do

- It does not read or save passwords, private keys or tokens. System apps handle login.
- It does not see your screen. It needs no Screen Recording, Accessibility or administrator access.
- It does not change routes, DNS, fixed IP addresses or `known_hosts`.

## Exported diagnostics

You see everything before exporting and choose where to save it. Device names, user names and full addresses are hidden unless you choose to include them. Check the file before you share it.
