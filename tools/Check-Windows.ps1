# Optional Windows x64 smoke test, run from an extracted package. Leaves the app running.
param([ValidateRange(10,300)][int]$Seconds=30)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot -Parent
$ui = Join-Path $root 'Blackbox.exe'
$core = Join-Path $root 'BlackboxCore.exe'
if (!(Test-Path -LiteralPath $ui) -or !(Test-Path -LiteralPath $core)) { throw 'Extract the entire package first.' }
if (Get-Process -Name Blackbox,BlackboxCore -ErrorAction SilentlyContinue) {throw 'Exit any running BLACKBOX instances first.'}
$entries = @(Get-Content -LiteralPath (Join-Path $root 'SHA256SUMS.txt'))
if ($entries.Count -ne 2) { throw 'Expected two checksums.' }
$seen = @{}
foreach ($line in $entries) {
    if ($line -notmatch '^([a-f0-9]{64})  (Blackbox(Core)?\.exe)$') { throw 'Unexpected checksum entry.' }
    if ($seen.ContainsKey($Matches[2])) {throw 'Duplicate checksum entry.'}
    $seen[$Matches[2]] = $true
    $want = $Matches[1]
    $path = Join-Path $root $Matches[2]
    if ((Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash -ne $want) {throw "Checksum mismatch on $path"}
}
$app = Start-Process -FilePath $ui -PassThru
for ($i=0; $i -lt 60; $i++) {
    Start-Sleep -Milliseconds 250
    $app.Refresh()
    if ($app.HasExited) {throw 'Dashboard exited before startup completed.'}
    $rec = Get-Process -Name BlackboxCore -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $core } | Select-Object -First 1
    if ($rec -and $app.MainWindowHandle -ne [IntPtr]::Zero -and $app.Responding) {break}
}
if (!$rec -or $app.MainWindowHandle -eq [IntPtr]::Zero -or !$app.Responding) { throw 'Dashboard or recorder startup timed out.' }
Write-Output 'PASS   Dashboard and recorder started.'
if (!$app.CloseMainWindow() -or !$app.WaitForExit(5000)) {throw 'Dashboard did not close to tray.'}
Start-Sleep -Seconds 2
$rec.Refresh()
if ($rec.HasExited) {throw 'Recorder unexpectedly exited with dashboard.'}
$start = $rec.TotalProcessorTime.TotalMilliseconds
$watch = [Diagnostics.Stopwatch]::StartNew()
Write-Output "Observing only BlackboxCore for $Seconds seconds."
Start-Sleep -Seconds $Seconds
$rec.Refresh()
if ($rec.HasExited) { throw 'Recorder stopped.' }
$cpu = 100 * ($rec.TotalProcessorTime.TotalMilliseconds - $start) / $watch.Elapsed.TotalMilliseconds / [Environment]::ProcessorCount
Write-Output ('Mean CPU share {0:N4}%   Working set at end {1:N2} MiB' -f $cpu,($rec.WorkingSet64/1MB))
Write-Output 'This measures the recorder alone. No FPS or stutter claim can be made from it.'
Write-Output 'Double-click the tray icon to reopen the dashboard or right-click it to exit.'
