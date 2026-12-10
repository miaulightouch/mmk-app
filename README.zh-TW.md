# MMK — Mabinogi Mobile kit

[English](README.md) · **正體中文** · [日本語](README.ja.md)

給 Mabinogi Mobile 用的被動式 DPS 計量與戰鬥分析工具。它透過 Npcap 讀取網路封包，不碰遊戲程序與記憶體。

- 支援版本：台灣版（TW）、日本版（JP）
- 即時 DPS 計量與圖表、單擊拆解、暴擊／強擊／連擊率、技能時間軸
- 戰鬥紀錄與重播、每日／每週任務進度
- 手機、平板遠端檢視，有 Tailscale 可走 HTTPS
- 系統匣模式、自動更新

## 安裝

Windows，並安裝 [Npcap](https://npcap.com/)。從 [releases](../../releases) 下載 `MMK.exe`，執行後在 設定 → 擷取 選擇網路卡。

## 遠端檢視

設定 → 遠端檢視 → 開啟「啟用遠端檢視」（Windows 防火牆詢問時請允許），再用手機開啟連結：在「用行動裝置開啟」對話框掃 QR code，
或從系統匣選單取得。連結帶有存取密鑰，拿到的人都能檢視，請只在信任的網路使用。手機要保持螢幕常亮需要 HTTPS：在電腦與手機安裝
[Tailscale](https://tailscale.com)，並在其管理後台 DNS 頁開啟 *HTTPS Certificates*，MMK 就會提供 `https://<機器>.<tailnet>.ts.net`。
「加入主畫面」可全螢幕開啟。檢視端為唯讀。`MMK.exe --web on|off`、`MMK.exe --quit` 可從命令列控制執行中的 MMK。

## 貢獻

建置、測試、發版與版本規則見 [CONTRIBUTING.md](CONTRIBUTING.md)（英文）。

## 風險
這是非官方工具，使用時請自行承擔與遊戲服務條款有關的風險。
