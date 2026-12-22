[CmdletBinding()]
param(
    [string]$Version = "latest",
    [string]$InstallDir = (Join-Path $env:LOCALAPPDATA "Andromeda\bin")
)

$ErrorActionPreference = "Stop"

$Repo = "Geervan/Andromeda"
$Asset = "Andromeda-win-x64.zip"
if ($Version -eq "latest") {
    $Url = "https://github.com/$Repo/releases/latest/download/$Asset"
} else {
    $Url = "https://github.com/$Repo/releases/download/$Version/$Asset"
}

$TmpZip = Join-Path ([System.IO.Path]::GetTempPath()) ("andromeda-install-" + [guid]::NewGuid().ToString("N") + ".zip")

try {
    Write-Host "Downloading Andromeda ($Version) from $Url..." -ForegroundColor Cyan
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    Invoke-WebRequest -Uri $Url -OutFile $TmpZip -UseBasicParsing

    Stop-Process -Name "andromeda-desktop", "andromed" -Force -ErrorAction SilentlyContinue
    Start-Sleep -Milliseconds 250

    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    Expand-Archive -Path $TmpZip -DestinationPath $InstallDir -Force

    $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    $Parts = @()
    if ($UserPath) {
        $Parts = $UserPath -split ";" | Where-Object { $_ -ne "" }
    }
    $Normalized = $InstallDir.TrimEnd("\").ToLowerInvariant()
    $HasEntry = $Parts | Where-Object { $_.TrimEnd("\").ToLowerInvariant() -eq $Normalized }
    if (-not $HasEntry) {
        $NextPath = (@($Parts + $InstallDir)) -join ";"
        [Environment]::SetEnvironmentVariable("Path", $NextPath, "User")
        Write-Host "Added $InstallDir to your User PATH." -ForegroundColor Green
    }

    if (-not (($env:Path -split ";") | Where-Object { $_.TrimEnd("\").ToLowerInvariant() -eq $Normalized })) {
        $env:Path = "$env:Path;$InstallDir"
    }

    Write-Host ""
    Write-Host "Andromeda installed to $InstallDir" -ForegroundColor Green
    Write-Host "  CLI     : andromeda doctor"
    Write-Host "  Desktop : andromeda-desktop"
    Write-Host "  MCP     : $(Join-Path $InstallDir 'andromeda-mcp.cjs')"
    Write-Host ""
    & (Join-Path $InstallDir "andromeda.exe") --help | Select-Object -First 3
} finally {
    Remove-Item -Force -ErrorAction SilentlyContinue $TmpZip
}

