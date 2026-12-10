# MMK — Mabinogi Mobile kit

**English** · [正體中文](README.zh-TW.md) · [日本語](README.ja.md)

A passive DPS meter and combat analyzer for Mabinogi Mobile. It reads network traffic through Npcap and
never touches the game process or its memory.

- Supported game versions: Taiwan (TW), Japan (JP)
- Live DPS meter and chart, with a hit-by-hit breakdown, crit / strike / combo rates and a skill timeline
- History with replay, and daily / weekly mission progress
- Remote view on a phone or tablet, over Tailscale HTTPS if you have it
- System tray mode, self-update

## Install

Windows with [Npcap](https://npcap.com/). Download `MMK.exe` from [releases](../../releases), run it, pick the
network adapter in Settings → Capture.

## Remote view

Settings → Remote view → turn on "Enable remote view" (allow Windows Firewall when asked), then open the link on your phone: scan the
QR code in the "Open on mobile device" dialog, or use the tray menu. The link carries an access key; anyone with it can view, so use it
only on networks you trust. For HTTPS, which a phone needs to keep its screen on, install [Tailscale](https://tailscale.com)
on the PC and the phone and enable *HTTPS Certificates* on the DNS page of its admin console; MMK then serves
`https://<machine>.<tailnet>.ts.net`. "Add to Home Screen" opens it full-screen. The viewer is read-only.
`MMK.exe --web on|off` and `MMK.exe --quit` control a running MMK from the command line.

## Contributing

Build, tests, release and versioning: [CONTRIBUTING.md](CONTRIBUTING.md).

## Risk
This is an unofficial tool. Use at your own risk with respect to the game's terms of service.
