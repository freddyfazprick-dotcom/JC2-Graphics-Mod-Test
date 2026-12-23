# JC2 diagnosis: checks a modded Just Cause 2 install and puts the evidence in one folder, JC2-Logs\diagnosis-<time> in the
# game folder. That folder is the only thing it writes; it erases its own older ones (and the zips it made before 1.2). Works in Windows PowerShell 5.1.
param([string]$Game, [string]$Out)
$ErrorActionPreference = 'Continue'
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$sep = [IO.Path]::DirectorySeparatorChar
function P { $r = $args[0]; for ($i = 1; $i -lt $args.Count; $i++) { $r = Join-Path $r $args[$i] }; $r }
$isWin = $env:OS -eq 'Windows_NT'

# ---- find the game
if (-not $Game) {
  $c = @($here, (Split-Path -Parent $here), 'D:\SteamLibrary\steamapps\common\Just Cause 2', 'C:\Program Files (x86)\Steam\steamapps\common\Just Cause 2')
  if ($isWin) {
    $steam = (Get-ItemProperty 'HKCU:\Software\Valve\Steam' -ErrorAction SilentlyContinue).SteamPath
    if ($steam) {
      $vdf = P $steam 'steamapps' 'libraryfolders.vdf'
      if (Test-Path -LiteralPath $vdf) { foreach ($m in [regex]::Matches((Get-Content -LiteralPath $vdf -Raw), '"path"\s+"([^"]+)"')) { $c += (P ($m.Groups[1].Value -replace '\\\\', '\') 'steamapps' 'common' 'Just Cause 2') } }
    }
  }
  foreach ($d in $c) { if ($d -and (Test-Path -LiteralPath (Join-Path $d 'JustCause2.exe') -ErrorAction SilentlyContinue)) { $Game = $d; break } }
  if (-not $Game) { $Game = (Read-Host 'Just Cause 2 was not found. Paste the game folder path').Trim('"') }
}
if (-not (Test-Path -LiteralPath (Join-Path $Game 'JustCause2.exe'))) { Write-Host "No JustCause2.exe in $Game - stopping." -ForegroundColor Red; exit 1 }
if (-not $Out) { $Out = Join-Path $Game 'JC2-Logs' }
$tmp = Join-Path $Out "diagnosis-$(Get-Date -Format 'yyyy-MM-dd_HH-mm-ss')"; New-Item -ItemType Directory -Force $tmp | Out-Null
foreach ($o in Get-ChildItem -LiteralPath $Out) {
  if ($o.FullName -ne (Get-Item -LiteralPath $tmp).FullName -and (($o.PSIsContainer -and $o.Name -match '^diagnosis-\d{4}-\d\d-\d\d_\d\d-\d\d-\d\d$') -or (-not $o.PSIsContainer -and $o.Name -match '^JC2-diagnosis-.*\.zip$'))) { Remove-Item -LiteralPath $o.FullName -Recurse -Force }
}
$lines = New-Object System.Collections.Generic.List[string]; $problems = New-Object System.Collections.Generic.List[string]
function Say($t, $col = 'Gray') { Write-Host $t -ForegroundColor $col; $lines.Add($t) }
function Bad($t) { Say "  PROBLEM: $t" 'Yellow'; $problems.Add($t) }
Say "JC2 diagnosis 1.4 - $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')" 'Cyan'
Say "game: $Game"

# ---- which version of each mod file is installed
$known = @{}
foreach ($l in Get-Content (Join-Path $here 'known.txt')) { $f = $l.Split('|'); if ($f.Count -eq 3) { $known[$f[0] + '|' + $f[1]] = $f[2] } }
function Version($path) {
  $n = [IO.Path]::GetFileName($path).ToLower(); $h = (Get-FileHash -LiteralPath $path -Algorithm SHA1).Hash.ToLower()
  if ($known.ContainsKey("$n|$h")) { $known["$n|$h"] } else { 'not one of ours / unknown version' }
}
Say "`nMod files:" 'Cyan'
$ver = @{}
foreach ($n in 'dxgi.dll', 'JC2Mod.dll', 'dinput8.dll', 'JC2Pack.exe', 'JC2Launch.exe', 'DX10_Shaders_F.shader_bundle') {
  $p = Join-Path $Game $n
  if (Test-Path -LiteralPath $p) { $i = Get-Item -LiteralPath $p; $ver[$n] = Version $p; Say ("  {0,-30} {1,11:N0} bytes  {2:yyyy-MM-dd HH:mm}  {3}" -f $n, $i.Length, $i.LastWriteTime, $ver[$n]) }
  else { Say "  $n - missing" }
}
foreach ($n in 'dxgi.dll', 'd3d11.dll', 'd3d10core.dll') { foreach ($d in @($Game, (Join-Path $Game 'dxvk'))) { $p = Join-Path $d $n; if ((Test-Path -LiteralPath $p) -and -not ($n -eq 'dxgi.dll' -and $d -eq $Game)) { Say ("  {0} {1:N0} bytes" -f $p.Substring($Game.Length + 1), (Get-Item -LiteralPath $p).Length) } } }

# ---- the exe
$fs = [IO.File]::Open((Join-Path $Game 'JustCause2.exe'), 'Open', 'Read', 'ReadWrite')
$b = New-Object byte[] 4096; [void]$fs.Read($b, 0, 4096); $exeLen = $fs.Length; $fs.Close()
$pe = [BitConverter]::ToInt32($b, 60); $laa = ([BitConverter]::ToUInt16($b, $pe + 22) -band 0x20) -ne 0
Say ("`nJustCause2.exe: {0:N0} bytes, 4 GB bit {1}" -f $exeLen, $(if ($laa) { 'ON' } else { 'off' })) 'Cyan'
if ($laa -and -not (Get-Process JustCause2 -ErrorAction SilentlyContinue)) { Bad 'the 4 GB bit was left on in the exe while the game is closed: the next start takes 90-100 s and can look like a crash. Run UNPATCH.bat.' }

# ---- containers, loose and packed
Say "`nWorld texture sets (sizes in MiB):" 'Cyan'
$limit = @{ 'general.blz' = 57.7; 'areaset13.blz' = 17.8 }
$packed = @{}; $man = P $Game 'JC2Pack' 'manifest.txt'
if (Test-Path -LiteralPath $man) { foreach ($l in [IO.File]::ReadLines($man)) { if ($l -match '^file (pc\d+) (.+) (\d+)$') { $packed[$Matches[2].ToLower()] = @($Matches[1], [int64]$Matches[3]) } } }
$dz = Join-Path $Game 'dropzone'; $dzp = Join-Path $Game 'dropzone_packed'
$names = @('general.blz') + (1..13 | ForEach-Object { 'areaset{0:00}.blz' -f $_ })
foreach ($n in $names) {
  foreach ($w in @(@($dz, 'dropzone (loose)'), @($dzp, 'dropzone_packed'))) {
    $p = Join-Path $w[0] $n
    if (Test-Path -LiteralPath $p) {
      $m = (Get-Item -LiteralPath $p).Length / 1MB; Say ("  {0,-14} {1,-17} {2,7:N1}  {3}" -f $n, $w[1], $m, (Version $p))
      if ($limit[$n] -and $m -gt $limit[$n]) { Bad ("{0} in {1} is {2:N1} MiB; the biggest one known to load is {3} MiB. This is Update 76's crash: install Update 77's world sets and run PACK.bat." -f $n, $w[1], $m, $limit[$n]) }
    }
  }
  if ($packed[$n]) {
    $m = $packed[$n][1] / 1MB; Say ("  {0,-14} {1,-17} {2,7:N1}" -f $n, "archive $($packed[$n][0])", $m)
    if ($limit[$n] -and $m -gt $limit[$n]) { Bad ("{0} inside archive {1} is {2:N1} MiB (limit {3}): run PACK.bat after installing Update 77's world sets." -f $n, $packed[$n][0], $m, $limit[$n]) }
    $l = Join-Path $dz $n; if (Test-Path -LiteralPath $l) { Bad "$n is both loose in dropzone and packed in $($packed[$n][0]): PACK.bat was not run after the last update." }
  }
}

# ---- dropzone, archives, broken textures
Say "`nDropzone and archives:" 'Cyan'
if (Test-Path -LiteralPath $dz) {
  $files = @(Get-ChildItem -LiteralPath $dz -File | Where-Object { $_.Name -notlike 'separate_files.*' }); $sum = ($files | Measure-Object Length -Sum).Sum
  Say ("  dropzone: {0} loose files, {1:N2} GB" -f $files.Count, ($sum / 1GB)); if ($sum -gt 1.75GB) { Bad 'the dropzone is close to or past the 2 GB the game can read: run PACK.bat.' }
  foreach ($z in $files | Where-Object { $_.Length -eq 0 }) { Bad "$($z.Name) in dropzone is empty (0 bytes)" }
  foreach ($z in $files | Where-Object { $_.Name -like '*.nlz' -and $_.Length -gt 9.0MB }) { Bad ("{0} is {1:N1} MiB, over the 9 MiB location limit" -f $z.Name, ($z.Length / 1MB)) }
  $n = 0; $bytesPer = @{ 'DXT1' = 8; 'DXT3' = 16; 'DXT5' = 16 }
  foreach ($z in $files | Where-Object { $_.Extension -eq '.dds' }) {
    $n++; $h = New-Object byte[] 128; $s = [IO.File]::Open($z.FullName, 'Open', 'Read', 'ReadWrite'); $got = $s.Read($h, 0, 128); $s.Close()
    if ($got -lt 128 -or [Text.Encoding]::ASCII.GetString($h, 0, 4) -ne 'DDS ') { Bad "$($z.Name) in dropzone is not a valid DDS texture"; continue }
    $cc = [Text.Encoding]::ASCII.GetString($h, 84, 4); $bh = [BitConverter]::ToInt32($h, 12); $bw = [BitConverter]::ToInt32($h, 16)
    if ($bytesPer[$cc]) { $need = 128 + [Math]::Max(1, [Math]::Floor(($bw + 3) / 4)) * [Math]::Max(1, [Math]::Floor(($bh + 3) / 4)) * $bytesPer[$cc]; if ($z.Length -lt $need) { Bad "$($z.Name) in dropzone is cut short ($($z.Length) bytes, needs $need)" } }
  }
  Say "  $n loose textures checked"
}
$arc = Join-Path $Game 'archives_win32'
if (Test-Path -LiteralPath $arc) {
  foreach ($t in Get-ChildItem -LiteralPath $arc -File | Sort-Object Name) {
    $x = ''
    if ($t.Extension -eq '.tab') {
      $a = Join-Path $arc ($t.BaseName + '.arc')
      if (-not (Test-Path -LiteralPath $a)) { Bad "$($t.Name) has no matching .arc" }
      elseif ($t.Length -lt 200MB -and $t.Length -ge 16) {
        # the archive must be at least as long as its table says
        $d = [IO.File]::ReadAllBytes($t.FullName); $end = [uint64]0; for ($o = 4; $o + 12 -le $d.Length; $o += 12) { $e = [uint64][BitConverter]::ToUInt32($d, $o + 4) + [BitConverter]::ToUInt32($d, $o + 8); if ($e -gt $end) { $end = $e } }
        $x = "{0} files" -f [Math]::Floor(($d.Length - 4) / 12); if ($end -gt (Get-Item -LiteralPath $a).Length) { Bad "$($t.BaseName).arc is shorter than its table says: damaged or cut off (run PACK.bat, or verify the files in Steam for pc0-pc8)" }
      }
    }
    Say ("  {0,-14} {1,14:N0}  {2:yyyy-MM-dd HH:mm}  {3}" -f $t.Name, $t.Length, $t.LastWriteTime, $x)
    if ($t.Name -like '*.tmp') { Bad "$($t.Name): PACK.bat was interrupted" }
  }
}

# ---- what the last runs said
Say "`nLast runs:" 'Cyan'
$scan = @(
  @('JC2Mod.log', 'JC2Mod .* loaded|SAFE MODE|FATAL|TextureGuard: unreadable|message box|COPY PROTECTION|DROPZONE|RemasterCheck: shader|Aim: .* presets|CrashDumps: (the game is quitting|.*->)'),
  @('JC2FX.log', 'JC2FX v|FAILED|falling back|4 GB patch|unloading'),
  @('JC2Pack.log', 'JC2Pack \d|ERROR|DONE|replace files|left in'),
  @('JC2Start.log', 'JC2Start \d|access violation|exception 0x|process ending'),
  @('JC2Launch.log', 'game ended|failed|hang watch'), @('JustCause2_d3d11.log', '^err'), @('JustCause2_dxgi.log', '^err|DXVK:'))
foreach ($s in $scan) {
  $p = Join-Path $Game $s[0]
  if (Test-Path -LiteralPath $p) { Say ("  {0} ({1:yyyy-MM-dd HH:mm})" -f $s[0], (Get-Item -LiteralPath $p).LastWriteTime); foreach ($m in @(Select-String -LiteralPath $p -Pattern $s[1] | Select-Object -Last 8)) { Say ("     " + $m.Line.Trim()) } }
}
# a real error box, not the start-up lines that merely mention one
$j = Join-Path $Game 'JC2Mod.log'
if (Test-Path -LiteralPath $j) { foreach ($m in @(Select-String -LiteralPath $j -Pattern 'the game shows a message box|TextureGuard: unreadable|FATAL:|FATAL fault|unhandled exception' | Select-Object -First 3)) { Bad ("last run, JC2Mod.log: " + $m.Line.Trim()) } }
# how the last run ended
$j = Join-Path $Game 'JC2Launch.log'
if (Test-Path -LiteralPath $j) {
  $m = Select-String -LiteralPath $j -Pattern 'game ended \(exit code (\d+)\) after (\d+) s' | Select-Object -Last 1
  if ($m) {
    $code = [uint32]$m.Matches[0].Groups[1].Value; $s = $m.Matches[0].Groups[2].Value
    if ($code -eq [uint32]3489660927) { Bad "the last run FROZE: it stopped responding and was closed after $s s in all" }
    elseif ($code -ge [uint32]2147483648) { Bad ("the last run CRASHED after {0} s (code 0x{1:X8})" -f $s, $code) }
  } elseif (Select-String -LiteralPath $j -Pattern 'game started' -Quiet) { Say '  the last run has no end in JC2Launch.log (still running, or the launcher was closed too)' }
}
$j = Join-Path $Game 'JC2Launch_hang.txt'
if (Test-Path -LiteralPath $j) { Say ("  freeze report JC2Launch_hang.txt from {0:yyyy-MM-dd HH:mm}" -f (Get-Item -LiteralPath $j).LastWriteTime) }

# ---- the computer
if ($isWin) {
  Say "`nComputer:" 'Cyan'
  $os = Get-CimInstance Win32_OperatingSystem -ErrorAction SilentlyContinue
  if ($os) { Say ("  {0} build {1}, RAM {2:N1} GB ({3:N1} free)" -f $os.Caption, $os.BuildNumber, ($os.TotalVisibleMemorySize / 1MB), ($os.FreePhysicalMemory / 1MB)) }
  foreach ($g in @(Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue)) { Say "  $($g.Name), driver $($g.DriverVersion), $($g.CurrentHorizontalResolution)x$($g.CurrentVerticalResolution) @ $($g.CurrentRefreshRate) Hz" }
  $q = Split-Path -Qualifier $Game; $dk = Get-PSDrive $q.TrimEnd(':') -ErrorAction SilentlyContinue
  if ($dk) { Say ("  drive {0} {1:N1} GB free" -f $q, ($dk.Free / 1GB)); if ($dk.Free -lt 5GB) { Bad "less than 5 GB free on $q" } }
  Say "`nWindows' own record of JC2 crashes (last 14 days):" 'Cyan'
  $ev = @(Get-WinEvent -FilterHashtable @{ LogName = 'Application'; Id = 1000, 1001, 1002; StartTime = (Get-Date).AddDays(-14) } -ErrorAction SilentlyContinue | Where-Object { $_.Message -match 'JustCause2' } | Select-Object -First 15)
  if (-not $ev) { Say '  none' }
  foreach ($e in $ev) { Say ("  {0:yyyy-MM-dd HH:mm:ss} id {1}: {2}" -f $e.TimeCreated, $e.Id, (($e.Message -split "`r?`n" | Where-Object { $_ -match 'module|code|offset|P\d+:|stopped interacting|hang' } | Select-Object -First 8) -join '; ')) }
}

# ---- did the PC itself go down? Windows' system log: unexpected shutdowns, blue screens, graphics driver resets, disk and hardware errors
function SystemEvents($events) {
  $rules = @(
    @('Kernel-Power', @(41), 'the PC reset or lost power without shutting down'),
    @('EventLog', @(6008), 'the shutdown before this start was unexpected'),
    @('WER-SystemErrorReporting|BugCheck', @(1001), 'blue screen'),
    @('^Display$', @(4101), 'the graphics driver stopped responding and was restarted'),
    @('nvlddmkm', @(), 'NVIDIA driver error'),
    @('WHEA', @(), 'hardware error (processor, memory or graphics bus)'),
    @('^(disk|Ntfs|Microsoft-Windows-Ntfs|stor.*)$', @(7, 11, 51, 55, 129, 153), 'disk error or disk not answering'))
  foreach ($e in $events) { foreach ($r in $rules) { if ($e.ProviderName -match $r[0] -and ($r[1].Count -eq 0 -or $r[1] -contains $e.Id)) { [pscustomobject]@{ Time = $e.TimeCreated; What = $r[2]; Id = $e.Id; Text = (("$($e.Message)" -split "`r?`n")[0]) }; break } } }
}
if ($isWin) {
  Say "`nThe PC itself (Windows' system log, last 7 days):" 'Cyan'
  $se = @(SystemEvents @(Get-WinEvent -FilterHashtable @{ LogName = 'System'; Level = 1, 2, 3; StartTime = (Get-Date).AddDays(-7) } -ErrorAction SilentlyContinue))
  if (-not $se) { Say '  no unexpected shutdown, blue screen, graphics driver reset or disk error' }
  foreach ($g in @($se | Group-Object What)) {
    Bad ("{0}: {1} time(s), last {2:yyyy-MM-dd HH:mm:ss}" -f $g.Name, $g.Count, ($g.Group | Sort-Object Time | Select-Object -Last 1).Time)
    foreach ($x in @($g.Group | Sort-Object Time -Descending | Select-Object -First 4)) { $t = $x.Text; if ($t.Length -gt 160) { $t = $t.Substring(0, 160) }; Say ("    {0:yyyy-MM-dd HH:mm:ss} id {1}: {2}" -f $x.Time, $x.Id, $t) }
  }
}

# ---- summary, then the files (user name removed from every text file)
Say "`n================ RESULT ================" 'Cyan'
if ($problems.Count) { $k = 0; foreach ($x in $problems) { $k++; Say "  $k. $x" 'Yellow' } } else { Say '  nothing obviously wrong found; the logs will tell more' 'Green' }
$user = [Environment]::UserName
function Clean($t) { if ($user -and $user.Length -gt 2) { [regex]::Replace($t, [regex]::Escape($user), '<user>', 'IgnoreCase') } else { $t } }
[IO.File]::WriteAllText((Join-Path $tmp 'DIAGNOSIS.txt'), (Clean ($lines -join "`r`n")))
foreach ($f in Get-ChildItem -LiteralPath $Game -File | Where-Object { $_.Extension -in '.log', '.ini', '.conf' -or $_.Name -match '^JC2.*\.txt$' }) {
  $t = [IO.File]::ReadAllText($f.FullName); if ($t.Length -gt 6MB) { $t = $t.Substring($t.Length - 6MB) }
  [IO.File]::WriteAllText((Join-Path $tmp $f.Name), (Clean $t))
}
foreach ($f in @($man, (P $Game 'JC2Pack' 'JC2Pack.log'))) { if (Test-Path -LiteralPath $f) { Copy-Item -LiteralPath $f -Destination (Join-Path $tmp ('JC2Pack_' + [IO.Path]::GetFileName($f))) } }
$list = foreach ($d in @($Game, $dz, $dzp, (P $Game 'JC2Mod' 'plugins'), (Join-Path $Game 'JC2Remaster'))) { if (Test-Path -LiteralPath $d) { foreach ($f in Get-ChildItem -LiteralPath $d -File) { "{0}`t{1}`t{2:yyyy-MM-dd HH:mm:ss}" -f $f.FullName.Substring($Game.Length).TrimStart($sep), $f.Length, $f.LastWriteTime } } }
[IO.File]::WriteAllLines((Join-Path $tmp 'files.txt'), [string[]]@($list))
# newest crash dump, if it is a small one (they hold parts of the game's memory: keep it private)
$dmp = Get-ChildItem -LiteralPath $Game -File -Filter '*.dmp' | Where-Object { $_.Length -lt 80MB } | Sort-Object LastWriteTime -Descending | Select-Object -First 1
if ($dmp) { Copy-Item -LiteralPath $dmp.FullName -Destination $tmp }
Write-Host "`nSaved in the folder: $tmp`nSend the files in it." -ForegroundColor Green
if ($isWin) { Start-Process explorer.exe "`"$tmp`"" }
