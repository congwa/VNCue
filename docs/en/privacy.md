# Privacy

[简体中文](../privacy.md)

VNCue has no accounts and no analytics. It uploads nothing.

## Network access

- **Local network**: finds Macs that offer Screen Sharing, Remote Login or File Sharing, and tests whether your saved Macs can be reached. It does not scan address ranges.
- **Tailscale**: if installed, VNCue asks the Tailscale app on this Mac for node status.
- **Nearby Macs**: when a Mac you paired or verified can't be found, VNCue checks the host keys of nearby Macs that have Remote Login on, in case it was renamed. It does not log in.
- **Paired Macs**: VNCue keeps an SSH tunnel to a Mac only after you click Pair and sign in to it. The two Macs tell each other their current host and computer names.
- **Update source**: contacted only when you click Check for Updates. Builds without an update source never contact one.

## What is stored on this Mac

Your preferences are in `~/Library/Application Support/io.github.congwa.vncue`: device names, host names, route choices, SSH user names and ports, shared folder names, fingerprints you confirmed, any different fingerprint seen and its address, Tailscale links and app settings. Only your account can read them.

After pairing, VNCue also stores the other Mac's identifier, user name and host key, the services you share, and a key made only for that pairing. The other Mac's public key is added to `~/.ssh/authorized_keys` with a `vncue:` mark. It can only run VNCue and cannot open a terminal.

Files dragged from the other Mac are saved to Downloads. Until they are complete they stay in a hidden folder there whose name starts with `.VNCue-`. It is deleted when the transfer is canceled or given up, or the first time files are received after VNCue restarts.

Removing or unpairing a Mac deletes everything saved for it except files you already received.

## What VNCue does not do

- It does not read your passwords, private keys or tokens. It saves only the keys it makes for pairing. System apps handle login, and the system `ssh` handles the sign-in when you pair.
- It does not see your screen. It needs no Screen Recording, Accessibility or administrator access.
- It does not change routes, DNS or fixed IP addresses, and does not edit `known_hosts`. When you first sign in to a Mac while pairing, the system `ssh` asks about its fingerprint and records it as usual.
- It does not look at or log what passes through the tunnel. It reads only the files you drag onto its icon and sends them through the tunnel straight to the Mac you chose, with no server in between.

## Exported diagnostics

You see everything before exporting and choose where to save it. Device names, user names and full addresses are hidden unless you choose to include them. Check the file before you share it.
