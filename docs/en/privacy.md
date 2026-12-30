# Privacy

[简体中文](../privacy.md)

VNCue has no accounts and no analytics. It uploads nothing.

Screen diagnostics use nettop locally to sample UDP endpoints and byte counters for avconferenced. VNCue matches these to the observed connection without reading screen content or packet payloads. Default reports omit full addresses. Full reports and local diagnostic commands can show both endpoints.

VNCue also uses nettop locally to read Screen Sharing's TCP connections: the other Mac's address, the interface, byte counts and round-trip time. This shows who is controlling this Mac and the live latency. It is read only while Screen Sharing is in use and is not saved. Screen content is not read.

With reconnect on expiry enabled, the viewer also samples bidirectional UDP counts after connection and checks whether Screen Sharing is active. The paired SSH control stream compares both TCP endpoints and carries temporary identifiers, consent responses and the expiry result. Only when the sole bound viewer leaves does the host query the last 12 seconds of system logs for specific processes and events. VNCue neither stores nor transmits those logs or activity IDs and requests no extra system privileges. Only the two device preferences persist.

## Network access

- **Local network**: finds Macs that offer Screen Sharing, Remote Login or File Sharing, and tests whether your saved Macs can be reached. It does not scan address ranges.
- **The Mac you are connected to**: while you control a Mac or are being controlled, VNCue sends it a few small packets every two seconds, the same kind the system `ping` sends, to measure latency. This stops when you disconnect.
- **Tailscale**: if it is installed and connected, VNCue asks the Tailscale app on this Mac for node status and finds your saved Macs by name. The query stays on this Mac.
- **Nearby Macs**: when a Mac you paired, or whose fingerprint was saved, can't be found, VNCue checks the host keys of nearby Macs that have Remote Login on, in case it was renamed. It does not log in.
- **Macs you connect to**: if a Mac isn't paired, VNCue reads and records its SSH fingerprint the first time you connect. For a Mac known only by IP address, it checks again when you connect. It does not log in.
- **Paired Macs**: VNCue keeps an SSH tunnel to a Mac only after you click Pair and sign in to it. The two Macs tell each other their current host and computer names.
- **Update source**: builds with an update source contact it once a day to check for and download a new version. No information about your devices is included. If you turn off Update automatically in About, it is contacted only when you click Check for Updates. Builds without an update source never contact one.

## What VNCue looks at on this Mac

After pairing, VNCue looks at which ports your own programs listen on and the commands that started them, to recognize web dev servers. This happens only on this Mac and the commands are not saved. The paired Mac is told only the names and ports of shared services.

## What is stored on this Mac

Your preferences are in `~/Library/Application Support/io.github.congwa.vncue`: device names, host names, route choices, SSH user names and ports, shared folder names, fingerprints recorded when connecting or confirmed by you, any different fingerprint seen and its address, Tailscale links and app settings. Only your account can read them.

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
