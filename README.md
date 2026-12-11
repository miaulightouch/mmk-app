# MMK — Mabinogi Mobile kit

**English** · [正體中文](README.zh-TW.md) · [日本語](README.ja.md)

[![Latest release](https://img.shields.io/github/v/release/miaulightouch/mmk-app?label=release)](../../releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

MMK is a passive DPS meter and companion app for Mabinogi Mobile on Windows. It reads the game's network traffic
through Npcap and never touches the game process or its memory.

<!-- Screenshots: put images under .github/ and list them here, e.g.
<p align="center">
  <img src=".github/screenshots/meter.png" width="49%" alt="Damage meter">
  <img src=".github/screenshots/analysis.png" width="49%" alt="Combat analysis">
</p>
-->

## Features

- **Damage meter**: live DPS ranking and chart for you and your party.
- **Combat analysis**: hit-by-hit damage breakdown, crit / strike / combo rates, skill timeline, DPS trend and
  comparison between players.
- **Fight history**: fights are saved and can be opened and replayed later.
- **Character and items**: equipment, currencies, bag and storage.
- **Daily / Weekly, Quests / Part-time Jobs**: what is left and when it renews.
- **Shop stock and Processing**: remaining purchases, restock times, and what the processing facilities are making.
- **Guild chat**.
- **Notifications** before processing finishes, missions or quests run out, or shops restock: in the app, as
  Windows notifications, on the overlay, or pushed to a phone. Quiet hours supported.
- **Overlay**: damage ranking, processing timers, notices and a minimap laid over the game window.
- **Remote view**: open MMK on a phone or tablet on the same network, or anywhere over Tailscale.
- **Tray mode and self-update**.
- Game versions: Taiwan (TW) and Japan (JP). Interface: 正體中文, 日本語, English.

## Requirements

- Windows 10 or 11, 64-bit, with the Microsoft Edge WebView2 Runtime (included in Windows 11; on Windows 10 it
  normally comes with Microsoft Edge, otherwise get it from
  [Microsoft](https://developer.microsoft.com/microsoft-edge/webview2/)).
- [Npcap](https://npcap.com/#download), installed with its default options.
- An internet connection on the first start, to download MMK's components from this repository's releases.

## Install

1. Install [Npcap](https://npcap.com/#download).
2. Download `MMK.exe` from the [latest release](../../releases/latest) and put it in a folder of its own choice.
   There is no installer: `MMK.exe` is the whole app.
3. Run `MMK.exe`. Enter the game world, then open **Settings → Capture** and pick the network adapter
   (**Test** shows which adapter carries game traffic).

### Updates

MMK checks this repository's releases at start and every few hours. When a new version is out, the side menu says
so; **Settings → About → Update and restart** downloads it, verifies its signature and restarts into it. Your
settings and fight history are kept.

### Uninstall

Quit MMK (tray menu → Quit), delete `MMK.exe`, and delete the data folder `%LOCALAPPDATA%\net.lightouch.mmk` if
you don't want to keep your settings and history.

## Usage

- **Damage meter** is the start page. Fights are split by time without combat; **Settings → Combat** sets that
  time, how long records are kept, and whether field fights are recorded.
- **Combat analysis** opens a saved or running fight. Drag on a chart to pick a time range; select players to
  compare them.
- **Overlay**: turn each panel on in **Settings → Overlay**, drag it into place over the game, then pin it.
- **Tray**: **Settings → Display** sets whether closing the window quits MMK or keeps it in the tray. Capture and
  recording go on in the tray.

### Remote view

1. **Settings → Remote view** → turn on **Enable remote view**, and allow it when Windows Firewall asks.
2. Press **Open on mobile device** in the side menu and scan the QR code with the phone (or use the tray menu).

The link carries an access key: anyone who has it can view, so share it only on networks you trust.
**Regenerate** makes old links stop working. The viewer is read-only; an **Admin mode** link can also change most
settings.

A phone needs HTTPS to keep its screen on and to receive push notifications. Install
[Tailscale](https://tailscale.com) on the PC and the phone, enable *HTTPS Certificates* on the DNS page of the
Tailscale admin console, and turn on **Tailscale secure connection**; MMK then serves
`https://<machine>.<tailnet>.ts.net`. On the phone, "Add to Home Screen" opens it full-screen.

### Command line

```
MMK.exe --web on|off   turn remote view on or off in the running MMK
MMK.exe --quit         quit the running MMK
```

## FAQ

**Does MMK change the game or read its memory?**
No. It only reads network traffic that reaches your PC, through Npcap. It sends nothing to the game.

**Settings → Capture says there is no game traffic.**
Enter the game world first (not the title screen), then press **Test**. If you play through a VPN, pick the VPN's
adapter. If Npcap was installed with *Restrict Npcap driver's access to Administrators only*, run MMK as
administrator or reinstall Npcap without that option
([Npcap Users' Guide](https://npcap.com/guide/npcap-users-guide.html)).

**Windows SmartScreen warns about `MMK.exe`.**
`MMK.exe` is not signed with a Windows code-signing certificate, so SmartScreen may warn about it. Download it only
from this repository's releases; choose *More info → Run anyway*.

**Where is my data?**
In `%LOCALAPPDATA%\net.lightouch.mmk`: settings, fight history and downloaded components. If that folder also
holds packet logs (`.pcap`), they contain account data: don't share them.

**Is it allowed by the game's terms of service?**
MMK is an unofficial tool, not made or endorsed by the game's publishers. Use it at your own risk with respect to
the game's terms of service.

## Contributing

Report bugs in [Issues](../../issues); pull requests are welcome. Build, tests, release and versioning:
[CONTRIBUTING.md](CONTRIBUTING.md).

## License

[MIT](LICENSE). Mabinogi Mobile and its names belong to their respective owners.
