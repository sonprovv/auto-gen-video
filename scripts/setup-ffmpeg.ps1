# Downloads a portable FFmpeg build (Gyan, via GitHub releases) into
# tools/ffmpeg, which git ignores. Nothing is installed system-wide and PATH
# is not touched.
param([switch]$Force)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$root = Split-Path -Parent $PSScriptRoot
$dest = Join-Path $root 'tools\ffmpeg'
$ffmpeg = Join-Path $dest 'ffmpeg.exe'
$ffprobe = Join-Path $dest 'ffprobe.exe'

if (-not $Force -and (Test-Path $ffmpeg) -and (Test-Path $ffprobe)) {
    Write-Host "FFmpeg already present in $dest"
    & $ffmpeg -hide_banner -version | Select-Object -First 1
    return
}

$release = Invoke-RestMethod 'https://api.github.com/repos/GyanD/codexffmpeg/releases/latest' -UseBasicParsing
$asset = $release.assets | Where-Object { $_.name -like '*essentials_build.zip' } | Select-Object -First 1
if (-not $asset) { throw "No essentials build in release $($release.tag_name)" }

$tmp = Join-Path ([IO.Path]::GetTempPath()) ('rca-ffmpeg-' + [guid]::NewGuid())
New-Item -ItemType Directory $tmp | Out-Null
try {
    $zip = Join-Path $tmp $asset.name
    Write-Host "Downloading $($asset.browser_download_url)"
    Invoke-WebRequest $asset.browser_download_url -OutFile $zip -UseBasicParsing
    if ($asset.digest -and $asset.digest.StartsWith('sha256:')) {
        $expected = $asset.digest.Substring(7).ToLower()
        $actual = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
        if ($expected -ne $actual) { throw "SHA-256 mismatch: expected $expected, got $actual" }
        Write-Host 'SHA-256 verified'
    }
    Expand-Archive $zip -DestinationPath $tmp
    $bin = (Get-ChildItem $tmp -Recurse -Filter ffmpeg.exe | Select-Object -First 1).DirectoryName
    New-Item -ItemType Directory -Force $dest | Out-Null
    Copy-Item (Join-Path $bin 'ffmpeg.exe'), (Join-Path $bin 'ffprobe.exe') $dest -Force
    Write-Host "FFmpeg $($release.tag_name) installed to $dest"
    & $ffmpeg -hide_banner -version | Select-Object -First 1
} finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
