# Runs MMK for a while and reports the app's own per-second status (latency, CPU, RAM of
# MMK + its WebView2 processes), averaged over the run after a warm-up.
# usage: pwsh tools/measure.ps1 -Exe <MMK.exe> [-Seconds 40] [-Replay file.pcap,1] [-BrowserArgs "..."]
# -Replay and -BrowserArgs need a dev build (npm run build); a release build only measures live capture, and removes
# WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS at start (src-tauri/src/debugging.rs).
param([string]$Exe, [int]$Seconds = 40, [int]$Warmup = 10, [string]$Replay, [string]$BrowserArgs)
$log = Join-Path $env:TEMP "mmk-measure-$PID.jsonl"
Remove-Item $log -ErrorAction SilentlyContinue
$env:MMK_STATUS_LOG = $log
if ($Replay) { $env:MMK_REPLAY = $Replay }
if ($BrowserArgs) { $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = $BrowserArgs }
$p = Start-Process $Exe -PassThru
Start-Sleep ($Warmup + $Seconds)
$self = Get-Process -Id $p.Id -ErrorAction SilentlyContinue
Stop-Process -Id $p.Id -ErrorAction SilentlyContinue
Remove-Item env:MMK_STATUS_LOG, env:MMK_REPLAY, env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS -ErrorAction SilentlyContinue
$rows = Get-Content $log | Select-Object -Skip $Warmup | ForEach-Object { $_ | ConvertFrom-Json }
if (-not $rows) { "no status lines"; return }
$avg = { param($f) [math]::Round(($rows | ForEach-Object $f | Measure-Object -Average).Average, 3) }
$max = { param($f) [math]::Round(($rows | ForEach-Object $f | Measure-Object -Maximum).Maximum, 3) }
[pscustomobject]@{
  samples = $rows.Count
  appCpuPct = & $avg { $_.usage.appCpu }
  webviewCpuPct = & $avg { $_.usage.webviewCpu }
  appMB = & $avg { $_.usage.appMb }
  appPrivateMB_GetProcess = if ($self) { [math]::Round($self.PrivateMemorySize64 / 1MB, 1) } else { $null }
  webviewMB = & $avg { $_.usage.webviewMb }
  webviewProcs = & $max { $_.usage.webviewProcs }
  latencyAvgMs = & $avg { $_.latencyAvgMs }
  latencyMaxMs = & $max { $_.latencyMaxMs }
  messages = ($rows | Select-Object -Last 1).messages
} | Format-List | Out-String

