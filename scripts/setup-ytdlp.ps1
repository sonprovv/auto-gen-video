# Downloads the standalone yt-dlp.exe into tools/yt-dlp (project-local, no
# global install, no PATH change). Re-run to update.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$dir = Join-Path $root 'tools\yt-dlp'
New-Item -ItemType Directory -Force $dir | Out-Null
$exe = Join-Path $dir 'yt-dlp.exe'
$url = 'https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe'
Write-Host "Downloading $url"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
Invoke-WebRequest -Uri $url -OutFile "$exe.partial" -UseBasicParsing
Move-Item -Force "$exe.partial" $exe
& $exe --version
Write-Host "yt-dlp ready: $exe"
