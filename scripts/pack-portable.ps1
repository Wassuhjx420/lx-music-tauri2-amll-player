# pack-portable.ps1
# Assemble an installation-free Portable ZIP for LX Music from the release build.
# Compatible with Windows PowerShell 5.1.
# Prerequisite: run `npx tauri build` first so that
#   src-tauri\target\release\lx-music-tauri2-amll-player.exe exists.

param(
    [string]$OutputDir = ''
)

$ErrorActionPreference = 'Stop'

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$repoRoot = Split-Path -Parent $scriptDir

# 1. Read version from tauri.conf.json
$confPath = Join-Path $repoRoot 'src-tauri\tauri.conf.json'
if (-not (Test-Path -LiteralPath $confPath -PathType Leaf)) {
    Write-Host "[ERROR] Cannot find $confPath" -ForegroundColor Red
    exit 1
}
$conf = Get-Content -LiteralPath $confPath -Raw -Encoding UTF8 | ConvertFrom-Json
$version = [string]$conf.version
if ([string]::IsNullOrWhiteSpace($version)) {
    Write-Host "[ERROR] Failed to read 'version' from $confPath" -ForegroundColor Red
    exit 1
}

# 2. Check release executable
$exePath = Join-Path $repoRoot 'src-tauri\target\release\lx-music-tauri2-amll-player.exe'
if (-not (Test-Path -LiteralPath $exePath -PathType Leaf)) {
    Write-Host "[ERROR] Release executable not found: $exePath" -ForegroundColor Red
    Write-Host "        Please run 'npx tauri build' first, then re-run this script." -ForegroundColor Yellow
    exit 1
}

# 3. Choose a staging directory (prefer F:\DevCache\tmp, fallback to %TEMP%)
$stagingRoot = ''
if (Test-Path -LiteralPath 'F:\' -PathType Container) {
    $preferred = 'F:\DevCache\tmp'
    if (-not (Test-Path -LiteralPath $preferred -PathType Container)) {
        try {
            New-Item -ItemType Directory -Path $preferred -Force | Out-Null
        } catch {
            $preferred = ''
        }
    }
    if ($preferred -ne '') {
        $stagingRoot = $preferred
    }
}
if ($stagingRoot -eq '') {
    $stagingRoot = $env:TEMP
    if ([string]::IsNullOrWhiteSpace($stagingRoot)) {
        $stagingRoot = Join-Path ([System.IO.Path]::GetTempPath()) 'lx-portable'
    }
}

$stageDir = Join-Path $stagingRoot ('lx-music-portable-' + $version + '-' + [System.Guid]::NewGuid().ToString('N').Substring(0, 8))

# 4. Output location
if ([string]::IsNullOrWhiteSpace($OutputDir)) {
    $OutputDir = Join-Path $repoRoot 'src-tauri\target\release\bundle\portable'
}
if (-not (Test-Path -LiteralPath $OutputDir -PathType Container)) {
    New-Item -ItemType Directory -Path $OutputDir -Force | Out-Null
}
$zipPath = Join-Path $OutputDir ("LX-Music_${version}_x64-portable.zip")

$utf8Bom = New-Object System.Text.UTF8Encoding($true)

try {
    New-Item -ItemType Directory -Path $stageDir -Force | Out-Null

    # 5. Main executable (renamed to the product display name)
    Copy-Item -LiteralPath $exePath -Destination (Join-Path $stageDir 'LX Music.exe') -Force

    # 6. Portable marker file (empty). Its mere presence next to the exe enables
    #    portable mode: all user data is stored in <exe dir>\LxDatas.
    [System.IO.File]::WriteAllBytes((Join-Path $stageDir 'portable'), [byte[]]@())

    # 7. Readme
    $readme = @"
LX Music 便携版使用说明
========================

版本：$version

1. 本压缩包为免安装便携版，解压到任意文件夹即可使用。
2. 请保持目录结构完整，不要单独移动 "LX Music.exe"。
3. 程序目录中的 "portable" 文件是便携模式标记，请勿删除；
   删除后程序将改用系统默认的用户数据目录（%AppData%\cn.toside.music.desktop\LxDatas）。
4. 便携模式下，配置、歌单数据库、歌词缓存、WebView2 数据等全部保存在
   程序所在目录的 "LxDatas" 文件夹内，不会写入系统 AppData。
5. 如需备份或迁移，直接复制整个程序文件夹即可。
6. 运行环境：Windows 10/11 x64，系统需已安装 Microsoft Edge WebView2 运行时。

LX Music
"@
    [System.IO.File]::WriteAllText((Join-Path $stageDir '使用说明-便携版.txt'), $readme, $utf8Bom)

    # 8. Build the zip
    if (Test-Path -LiteralPath $zipPath -PathType Leaf) {
        Remove-Item -LiteralPath $zipPath -Force
    }
    Compress-Archive -Path (Join-Path $stageDir '*') -DestinationPath $zipPath -Force

    Write-Host "[OK] Portable package created:" -ForegroundColor Green
    Write-Host "     $zipPath"
} finally {
    if (Test-Path -LiteralPath $stageDir -PathType Container) {
        Remove-Item -LiteralPath $stageDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
