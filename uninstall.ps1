# Удаление Nocturne (музыка не затрагивается)
Stop-Process -Name nocturne-pc -Force -ErrorAction SilentlyContinue
Start-Sleep -Milliseconds 500
Remove-Item "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Nocturne.lnk" -ErrorAction SilentlyContinue
Remove-ItemProperty "HKCU:\Software\Microsoft\Windows\CurrentVersion\Run" -Name Nocturne -ErrorAction SilentlyContinue
Remove-ItemProperty "HKCU:\Software\RegisteredApplications" -Name Nocturne -ErrorAction SilentlyContinue
foreach ($e in "mp3","flac","m4a","ogg","wav") {
    Remove-ItemProperty "HKCU:\Software\Classes\.$e\OpenWithProgids" -Name "Nocturne.mp3" -ErrorAction SilentlyContinue
}
Remove-Item "HKCU:\Software\Classes\Nocturne.mp3", "HKCU:\Software\Nocturne" -Recurse -ErrorAction SilentlyContinue
Remove-Item "$env:LOCALAPPDATA\Nocturne", "$env:APPDATA\Nocturne" -Recurse -ErrorAction SilentlyContinue
