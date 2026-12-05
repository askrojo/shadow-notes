# Pairing survives a Windows update: installs the old installer (what Rohit has),
# starts the app so it makes its sync key, adds a paired device, then installs the
# new installer over it the way an update goes (no uninstall) and starts the new
# app. The key and the paired device must still be there.
#
#   pwsh desktop/scripts/windows-upgrade.ps1 <folder with the old .exe> <folder with the new .exe>
param([string]$Old, [string]$New)
$ErrorActionPreference = 'Stop'
$failed = 0
function Pass($m) { Write-Host "PASS  $m" }
function Fail($m) { Write-Host "FAIL  $m"; $script:failed++ }

$data = Join-Path $env:APPDATA 'app.shadow.notepad\sync'
$id = Join-Path $data 'identity.json'
$peers = Join-Path $data 'peers.json'

function Install($dir, $what) {
  $exe = Get-ChildItem $dir -Filter *.exe | Select-Object -First 1
  if (-not $exe) { throw "no installer in $dir" }
  Write-Host "== install $what ($($exe.Name)) silently"
  $p = Start-Process $exe.FullName -ArgumentList '/S' -Wait -PassThru
  if ($p.ExitCode -ne 0) { throw "$what installer exited with $($p.ExitCode)" }
}

function AppExe {
  $roots = @((Join-Path $env:LOCALAPPDATA 'shadow notes'), (Join-Path $env:ProgramFiles 'shadow notes'))
  foreach ($r in $roots) {
    if (Test-Path $r) {
      $e = Get-ChildItem $r -Filter *.exe | Where-Object { $_.Name -notmatch 'uninstall' } | Select-Object -First 1
      if ($e) { return $e.FullName }
    }
  }
  throw 'the installed app was not found'
}

function RunApp($what) {
  $exe = AppExe
  Write-Host "== start $what ($exe) for 25 s"
  $p = Start-Process $exe -PassThru
  for ($i = 0; $i -lt 25; $i++) { Start-Sleep 1; if ($p.HasExited) { break } }
  if ($p.HasExited) { Write-Host "  it exited by itself with $($p.ExitCode)" } else { Stop-Process -Id $p.Id -Force }
  Get-Process | Where-Object { $_.Path -eq $exe } | Stop-Process -Force -ErrorAction SilentlyContinue
  Start-Sleep 2
}

function KeyOf { if (Test-Path $id) { (Get-Content $id -Raw | ConvertFrom-Json).public } else { '' } }

# 1. The old version, as it is on Rohit's PC.
Install $Old 'the old version'
RunApp 'the old version'
$before = KeyOf
if ($before) { Pass "the old version made its sync key ($($before.Substring(0, 16))...)" } else { Fail "the old version made its sync key (no $id)"; exit 1 }

# A paired phone, written the way the app keeps it (id = BLAKE2s of the key, 8 bytes).
$key = -join ((1..32) | ForEach-Object { '{0:x2}' -f (Get-Random -Maximum 256) })
$peerId = python -c "import hashlib,sys; print(hashlib.blake2s(bytes.fromhex(sys.argv[1])).hexdigest()[:16])" $key
$peer = @(@{ id = $peerId; name = 'Pixel 7a'; key = $key; addrs = @('192.168.1.20:47821'); last_sync = $null; paired_at = 1796400000000 })
ConvertTo-Json -InputObject $peer -Depth 4 | Set-Content $peers -Encoding utf8NoBOM
RunApp 'the old version, with the phone paired'
if ((Get-Content $peers -Raw) -match $peerId) { Pass 'the old version keeps the paired phone' } else { Fail 'the old version keeps the paired phone' }

# 2. The update: the new installer over the old version.
Install $New 'the new version'
if ((KeyOf) -eq $before) { Pass 'the installer kept the sync key' } else { Fail 'the installer kept the sync key' }
if ((Test-Path $peers) -and ((Get-Content $peers -Raw) -match $peerId)) { Pass 'the installer kept the paired phone' } else { Fail 'the installer kept the paired phone' }

# 3. The new app reads them as they are.
RunApp 'the new version'
if ((KeyOf) -eq $before) { Pass 'the new version uses the same sync key' } else { Fail "the new version uses the same sync key (now $(KeyOf))" }
if ((Test-Path $peers) -and ((Get-Content $peers -Raw) -match $peerId)) { Pass 'the new version is still paired with the phone' } else { Fail 'the new version is still paired with the phone' }
Get-ChildItem $data -Recurse | Select-Object -First 20 | ForEach-Object { Write-Host "  $($_.FullName.Substring($data.Length))" }

if ($failed -gt 0) { Write-Host "$failed failed"; exit 1 }
Write-Host 'Windows upgrade: all passed'
