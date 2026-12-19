@echo off
rem Lists files that exist more than once anywhere in the dropzone folder.
rem The game loads files by name, so with duplicates only one of them is used, and you can't tell which.
cd /d "%~dp0"
if not exist "dropzone" (
  echo Put this file next to JustCause2.exe, in the same folder as "dropzone", then run it again.
  pause
  exit /b
)
echo Checking dropzone for files with the same name...
echo.
powershell -NoProfile -Command "$d = Get-ChildItem 'dropzone' -Recurse -File | Group-Object Name | Where-Object Count -gt 1; if ($d) { foreach ($g in $d) { Write-Host ('DUPLICATE: ' + $g.Name) -ForegroundColor Yellow; foreach ($f in $g.Group) { Write-Host ('    ' + $f.FullName) } }; Write-Host ''; Write-Host 'Keep ONE copy of each (for weapons.bin: the one from Real Life) and delete the others.' -ForegroundColor Yellow } else { Write-Host 'No duplicates found. Good.' -ForegroundColor Green }; $w = Get-ChildItem 'dropzone' -Recurse -File -Filter 'weapons.bin'; Write-Host ''; Write-Host ('weapons.bin copies in dropzone: ' + $w.Count)"
echo.
pause
