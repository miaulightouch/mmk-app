# MMK — Mabinogi Mobile kit

[English](README.md) · **正體中文** · [日本語](README.ja.md)

[![Latest release](https://img.shields.io/github/v/release/miaulightouch/mmk-app?label=release)](../../releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

MMK 是 Windows 上給 Mabinogi Mobile 用的被動式 DPS 計量與輔助工具。它透過 Npcap 讀取遊戲的網路封包，不碰遊戲程序與記憶體。

<!-- 截圖：圖片放在 .github/ 底下，列在這裡，例如
<p align="center">
  <img src=".github/screenshots/meter.png" width="49%" alt="傷害統計">
  <img src=".github/screenshots/analysis.png" width="49%" alt="戰鬥分析">
</p>
-->

## 功能

- **傷害統計**：自己與隊伍的即時 DPS 排行與圖表。
- **戰鬥分析**：逐擊傷害拆解、暴擊／強擊／連擊率、技能時間軸、DPS 趨勢與玩家比較。
- **戰鬥紀錄**：每場戰鬥都會保存，之後可以開啟、重播。
- **角色與物品**：裝備、貨幣、背包與倉庫。
- **每日／每週、任務／兼職**：還剩什麼、何時重置。
- **商店庫存追蹤、加工追蹤**：剩餘購買次數、補貨時間，以及加工設施正在做什麼。
- **公會聊天**。
- **通知**：加工完成、任務或每日／每週快到期、商店補貨前提醒；可送到 App 內、Windows 通知、懸浮窗或手機推播，支援勿擾時段。
- **懸浮窗**：在遊戲視窗上顯示傷害排行、加工倒數、通知與小地圖。
- **遠端檢視**：在同一網路的手機、平板上開啟 MMK，或透過 Tailscale 從任何地方開啟。
- **系統匣模式、自動更新**。
- 支援版本：台灣版（TW）、日本版（JP）。介面語言：正體中文、日本語、English。

## 系統需求

- Windows 10 或 11（64 位元），並有 Microsoft Edge WebView2 Runtime（Windows 11 內建；Windows 10 通常隨 Microsoft Edge 安裝，沒有的話可從 [Microsoft](https://developer.microsoft.com/microsoft-edge/webview2/) 下載）。
- [Npcap](https://npcap.com/#download)，以預設選項安裝。
- 第一次啟動需要網路，從本 repo 的 releases 下載 MMK 的元件。

## 安裝

1. 安裝 [Npcap](https://npcap.com/#download)。
2. 從[最新版本](../../releases/latest)下載 `MMK.exe`，放在你想要的資料夾。沒有安裝程式，`MMK.exe` 就是整個 App。
3. 執行 `MMK.exe`。進入遊戲世界後，到 **設定 → 擷取** 選擇網路卡（按 **測試** 可看出哪張網路卡有遊戲流量）。

### 更新

MMK 啟動時以及之後每隔幾小時，會檢查本 repo 的 releases。有新版本時側邊選單會顯示；在 **設定 → 關於 → 更新並重新啟動** 會下載新版、驗證簽章並重新啟動。設定與戰鬥紀錄都會保留。

### 移除

結束 MMK（系統匣選單 → 結束），刪除 `MMK.exe`；若不保留設定與紀錄，再刪除資料夾 `%LOCALAPPDATA%\net.lightouch.mmk`。

## 使用方式

- **傷害統計** 是起始頁。戰鬥依無戰鬥的時間切分；在 **設定 → 戰鬥** 可設定這段時間、紀錄保留多久，以及是否記錄野外戰鬥。
- **戰鬥分析** 可開啟已保存或進行中的戰鬥。在圖表上拖曳選取時間範圍；選取多位玩家可比較。
- **懸浮窗**：在 **設定 → 懸浮窗** 開啟各面板，拖到遊戲上的位置後固定。
- **系統匣**：在 **設定 → 顯示** 設定關閉視窗時要結束 MMK 還是收進系統匣。收進系統匣時仍會繼續擷取與記錄。

### 遠端檢視

1. **設定 → 遠端檢視** → 開啟 **啟用遠端檢視**，Windows 防火牆詢問時請允許。
2. 按側邊選單的 **用行動裝置開啟**，用手機掃 QR code（也可從系統匣選單取得）。

連結帶有存取密鑰，拿到的人都能檢視，請只在信任的網路分享。按 **重新產生** 後舊連結會失效。檢視端為唯讀；**管理模式** 的連結還能修改大部分設定。

手機要保持螢幕常亮、接收推播通知需要 HTTPS。在電腦與手機安裝 [Tailscale](https://tailscale.com)，在 Tailscale 管理後台的 DNS 頁開啟 *HTTPS Certificates*，再開啟 **Tailscale 安全連線**，MMK 就會提供 `https://<機器>.<tailnet>.ts.net`。手機上「加入主畫面」可全螢幕開啟。

### 命令列

```
MMK.exe --web on|off   開啟或關閉執行中 MMK 的遠端檢視
MMK.exe --quit         結束執行中的 MMK
```

## 常見問題

**MMK 會修改遊戲或讀取遊戲記憶體嗎？**
不會。它只透過 Npcap 讀取送到你電腦的網路封包，不會送任何東西給遊戲。

**設定 → 擷取 顯示沒有遊戲流量。**
先進入遊戲世界（不是標題畫面），再按 **測試**。若透過 VPN 遊玩，請選 VPN 的網路卡。若安裝 Npcap 時勾了 *Restrict Npcap driver's access to Administrators only*，請以系統管理員身分執行 MMK，或不勾該選項重新安裝 Npcap（[Npcap Users' Guide](https://npcap.com/guide/npcap-users-guide.html)）。

**Windows SmartScreen 對 `MMK.exe` 跳出警告。**
`MMK.exe` 沒有 Windows 程式碼簽章憑證，所以 SmartScreen 可能會警告。請只從本 repo 的 releases 下載，再選 *其他資訊 → 仍要執行*。

**資料存在哪裡？**
在 `%LOCALAPPDATA%\net.lightouch.mmk`：設定、戰鬥紀錄與下載的元件。如果這個資料夾裡也有封包記錄檔（`.pcap`），裡面含有帳號資料，請勿分享。

**遊戲服務條款允許嗎？**
MMK 是非官方工具，並非遊戲營運方製作或認可。使用時請自行承擔與遊戲服務條款有關的風險。

## 貢獻

問題請回報到 [Issues](../../issues)，也歡迎送 pull request。建置、測試、發版與版本規則見 [CONTRIBUTING.md](CONTRIBUTING.md)（英文）。

## 授權

[MIT](LICENSE)。Mabinogi Mobile 及相關名稱歸其各自權利人所有。
