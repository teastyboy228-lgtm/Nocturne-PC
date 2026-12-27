# Сборка и установка Nocturne для текущего пользователя
$ErrorActionPreference = "Stop"
Set-Location $PSScriptRoot
Stop-Process -Name nocturne-pc -Force -ErrorAction SilentlyContinue
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "Сборка не удалась" }
$dir = "$env:LOCALAPPDATA\Nocturne"
New-Item -ItemType Directory -Force $dir | Out-Null
Start-Sleep -Milliseconds 500
Copy-Item .\target\release\nocturne-pc.exe $dir -Force
$link = (New-Object -ComObject WScript.Shell).CreateShortcut("$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Nocturne.lnk")
$link.TargetPath = "$dir\nocturne-pc.exe"
$link.Save()
Start-Process "$dir\nocturne-pc.exe"
Write-Host "Готово: Nocturne установлен."
