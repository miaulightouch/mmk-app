# Runs overlay_bench in both layouts and writes results.json next to the per-run files.
#   run.ps1 -Exe <path to overlay_bench.exe> [-Out dir] [-Secs 60] [-PresentMon <PresentMon.exe>] [-Gpu] [-Only res|move|click]
# res runs over the game's window when the game is open (no input is ever sent to it); move and click use a window
# of the bench's own. Esc during the click runs stops them.
param(
  [Parameter(Mandatory)] [string]$Exe,
  [string]$Out = (Join-Path $env:TEMP 'overlay-bench'),
  [int]$Secs = 60,
  [string]$PresentMon = '',
  # The process PresentMon records (the game; a self-test can name msedgewebview2.exe, which the panels keep drawing).
  [string]$PmTarget = 'MabinogiMobile.exe',
  [switch]$Gpu,
  [string]$Only = ''
)
$ErrorActionPreference = 'Stop'
New-Item -ItemType Directory -Force $Out | Out-Null
$exeName = Split-Path $Exe -Leaf
$cores = [Environment]::ProcessorCount
$gpuArg = @(); if ($Gpu) { $gpuArg = @('--gpu') }

function Bench-Pids {
  $own = @(Get-Process -Name ([IO.Path]::GetFileNameWithoutExtension($exeName)) -ErrorAction SilentlyContinue | ForEach-Object Id)
  $wv = @(Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" |
      Where-Object { $_.CommandLine -like "*--webview-exe-name=$exeName*" } | ForEach-Object { [int]$_.ProcessId })
  return @($own + $wv)
}

function Gpu-Of([int[]]$ids) {
  $util = 0.0; $ded = 0.0; $shared = 0.0
  foreach ($e in Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine) {
    if ($e.Name -match '^pid_(\d+)_' -and $ids -contains [int]$Matches[1]) { $util += [double]$e.UtilizationPercentage }
  }
  foreach ($m in Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUProcessMemory) {
    if ($m.Name -match '^pid_(\d+)_' -and $ids -contains [int]$Matches[1]) { $ded += [double]$m.DedicatedUsage; $shared += [double]$m.SharedUsage }
  }
  return @{ util = $util; dedicated_mb = $ded / 1MB; shared_mb = $shared / 1MB }
}

# Samples the bench's processes (and the game's) every ~2 s while `$proc` runs.
function Sample($proc, [int]$skip) {
  Start-Sleep -Seconds $skip
  $game = Get-Process -Name MabinogiMobile -ErrorAction SilentlyContinue | Select-Object -First 1
  $rows = @()
  $lastT = Get-Date; $lastCpu = @{}; $gameCpu = $null
  while (-not $proc.HasExited) {
    $ids = Bench-Pids
    $now = Get-Date
    $cpu = 0.0
    $priv = 0.0; $ws = 0.0
    foreach ($id in $ids) {
      $p = Get-Process -Id $id -ErrorAction SilentlyContinue
      if (-not $p) { continue }
      $t = $p.TotalProcessorTime.TotalSeconds
      if ($lastCpu.ContainsKey($id)) { $cpu += $t - $lastCpu[$id] }
      $lastCpu[$id] = $t
      $priv += $p.PrivateMemorySize64; $ws += $p.WorkingSet64
    }
    $g = Gpu-Of $ids
    $gc = $null
    if ($game) { $game.Refresh(); $gt = $game.TotalProcessorTime.TotalSeconds; if ($gameCpu -ne $null) { $gc = ($gt - $gameCpu) / ($now - $lastT).TotalSeconds / $cores * 100 }; $gameCpu = $gt }
    $dt = ($now - $lastT).TotalSeconds
    if ($rows.Count -gt 0 -or $lastCpu.Count -gt 0) {
      $rows += [pscustomobject]@{
        procs = $ids.Count; cpu_pct_machine = $cpu / $dt / $cores * 100; cpu_pct_core = $cpu / $dt * 100
        private_mb = $priv / 1MB; working_set_mb = $ws / 1MB
        gpu_util = $g.util; gpu_dedicated_mb = $g.dedicated_mb; gpu_shared_mb = $g.shared_mb; game_cpu_pct_machine = $gc
      }
    }
    $lastT = $now
    Start-Sleep -Seconds 2
  }
  return $rows | Select-Object -Skip 1
}

function Summary($rows, [string]$field) {
  $v = @($rows | ForEach-Object { $_.$field } | Where-Object { $_ -ne $null } | Sort-Object)
  if ($v.Count -eq 0) { return $null }
  return @{ n = $v.Count; mean = ($v | Measure-Object -Average).Average; p95 = $v[[int][math]::Round(($v.Count - 1) * 0.95)]; max = $v[-1] }
}

function Fps([string]$csv) {
  if (-not (Test-Path $csv)) { return $null }
  $r = Import-Csv $csv | Where-Object { $_.Application -eq $PmTarget }
  if (-not $r) { return $null }
  # FrameTime in the PresentMon AMD ships; MsBetweenPresents in the official 2.6.1.
  $col = @('FrameTime', 'MsBetweenPresents') | Where-Object { $r[0].PSObject.Properties.Name -contains $_ } | Select-Object -First 1
  $ft = @($r | ForEach-Object { [double]$_.$col } | Where-Object { $_ -gt 0 } | Sort-Object)
  $modes = $r | Group-Object PresentMode | ForEach-Object { @{ mode = $_.Name; frames = $_.Count } }
  return @{ column = $col; frames = $ft.Count; fps_mean = 1000 / ($ft | Measure-Object -Average).Average
    frametime_p99_ms = $ft[[int][math]::Round(($ft.Count - 1) * 0.99)]; present_modes = @($modes) }
}

function Run-Bench([string]$name, [string[]]$a, [switch]$Fps, [switch]$Sampled) {
  $json = Join-Path $Out "$name.json"
  Remove-Item $json -ErrorAction SilentlyContinue
  $pm = $null; $csv = Join-Path $Out "$name.presentmon.csv"; $pmLog = Join-Path $Out "$name.presentmon.log"
  # A file left by an earlier run must not be read as this one's.
  Remove-Item $csv, $pmLog, "$pmLog.err" -ErrorAction SilentlyContinue
  $proc = $null
  if ($a.Count -gt 0) { $proc = Start-Process -FilePath $Exe -ArgumentList ($a + $gpuArg + @('--out', $json)) -PassThru }
  if ($Fps -and $PresentMon) {
    Start-Sleep -Seconds 6
    # As a job (its own PowerShell, output kept), the way PresentMon wrote its file when run by hand; started with
    # Start-Process -WindowStyle Hidden it exited 0 without writing one (2026-12-10, cause unknown).
    $pm = Start-Job -ScriptBlock {
      param($exe, $csv, $secs, $target)
      # PresentMon writes no file when the process presents nothing in the window (the game draws only when its
      # picture changes: 2026-12-10, two PresentMon builds, game idle in front).
      $o = & $exe --process_name $target --output_file $csv --timed $secs --terminate_after_timed --stop_existing_session --session_name mmk_overlay_bench 2>&1
      [pscustomobject]@{ exit = $LASTEXITCODE; out = ($o | Out-String) }
    } -ArgumentList @($PresentMon, $csv, [string]($Secs - 5), $PmTarget)
  }
  $rows = @()
  if ($Sampled -and $proc) { $rows = Sample $proc 5 }
  if ($proc) { $proc.WaitForExit() } else { Start-Sleep -Seconds $Secs }
  $pmResult = $null
  if ($pm) { $pmResult = Receive-Job $pm -Wait -AutoRemoveJob; $pmResult.out | Set-Content $pmLog -Encoding utf8 }
  $res = [ordered]@{ name = $name }
  if (Test-Path $json) { $res.bench = Get-Content $json -Raw | ConvertFrom-Json }
  if ($rows.Count) {
    $res.samples = $rows.Count
    foreach ($f in 'cpu_pct_machine', 'cpu_pct_core', 'private_mb', 'working_set_mb', 'gpu_util', 'gpu_dedicated_mb', 'gpu_shared_mb', 'game_cpu_pct_machine', 'procs') {
      $res[$f] = Summary $rows $f
    }
  }
  if ($pm) {
    $res.fps = Fps $csv; $res.presentmon_exit = $pmResult.exit; $res.presentmon_csv = (Test-Path $csv)
    if (Test-Path $csv) { $f = Get-Item $csv; $res.presentmon_csv_bytes = $f.Length; $res.presentmon_csv_time = $f.LastWriteTime.ToString('o') }
    $res.presentmon_out = (Get-Content $pmLog -ErrorAction SilentlyContinue | Select-Object -Last 20) -join "`n"
  }
  return $res
}

$game = [bool](Get-Process -Name MabinogiMobile -ErrorAction SilentlyContinue)
$all = [ordered]@{ started = (Get-Date).ToString('o'); game_open = $game; gpu = [bool]$Gpu; cores = $cores; runs = @() }
if (-not $Only -or $Only -eq 'res') {
  $target = if ($game) { 'game' } else { 'dummy' }
  if ($game -and $PresentMon) { $all.runs += Run-Bench 'baseline' @() -Fps }
  foreach ($m in 'small', 'big') {
    $all.runs += Run-Bench "res-$m" @('--mode', $m, '--task', 'res', '--secs', [string]$Secs, '--target', $target) -Fps:$game -Sampled
  }
}
if (-not $Only -or $Only -eq 'move') {
  foreach ($f in 400, 16) { foreach ($m in 'small', 'big') {
    $all.runs += Run-Bench "move-$m-$f" @('--mode', $m, '--task', 'move', '--secs', '10', '--follow-ms', [string]$f)
  } }
}
if (-not $Only -or $Only -eq 'click') {
  foreach ($m in 'small', 'big') {
    $all.runs += Run-Bench "click-$m" @('--mode', $m, '--task', 'click', '--clicks', '120')
  }
}
$all.finished = (Get-Date).ToString('o')
$all | ConvertTo-Json -Depth 8 | Set-Content (Join-Path $Out 'results.json') -Encoding utf8
Write-Output (Join-Path $Out 'results.json')
