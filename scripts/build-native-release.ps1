param(
    [string]$OutDir = "dist-native",
    [string]$Version = "",
    [switch]$BundleMedia,
    [switch]$CreateZip,
    [switch]$CreateInstaller,
    [switch]$GenerateChecksums,
    [switch]$Locked
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    if ([string]::IsNullOrWhiteSpace($Version)) {
        $cargoTomlPath = Join-Path $root "Cargo.toml"
        $cargoToml = Get-Content -LiteralPath $cargoTomlPath -Raw
        $inWorkspacePkg = $false
        foreach ($line in ($cargoToml -split "`r?`n")) {
            $trimmed = $line.Trim()
            if ($trimmed -match '^\[(.+)\]$') {
                $inWorkspacePkg = ($matches[1] -eq 'workspace.package')
                continue
            }
            if ($inWorkspacePkg -and $trimmed -match '^version\s*=\s*"([^"]+)"') {
                $Version = $matches[1]
                break
            }
        }
        if ([string]::IsNullOrWhiteSpace($Version)) {
            throw "Could not determine workspace version from Cargo.toml; pass -Version explicitly."
        }
    }
    $cleanVersion = $Version.Trim().TrimStart('v', 'V')

    if ($BundleMedia) {
        $global:LASTEXITCODE = 0
        & (Join-Path $PSScriptRoot "bundle-media-bins.ps1") -OutDir "target/release"
        if ($LASTEXITCODE -and $LASTEXITCODE -ne 0) {
            throw "bundle-media-bins.ps1 failed with exit code $LASTEXITCODE"
        }
    }

    Write-Host "Building native pure-Rust ORCA Enterprise v$cleanVersion..."
    $cargoArgs = @("build", "--release", "-p", "orca-app")
    if ($Locked) {
        $cargoArgs += "--locked"
    }
    & cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) {
        throw "cargo $($cargoArgs -join ' ') failed with exit code $LASTEXITCODE"
    }

    $resolvedOut = if ([System.IO.Path]::IsPathRooted($OutDir)) {
        $OutDir
    } else {
        Join-Path $root $OutDir
    }
    New-Item -ItemType Directory -Force $resolvedOut | Out-Null

    $stagingDir = Join-Path $resolvedOut "staging"
    if (Test-Path $stagingDir) {
        Remove-Item -LiteralPath $stagingDir -Recurse -Force
    }
    New-Item -ItemType Directory -Force $stagingDir | Out-Null

    $binName = if ($IsLinux -or $IsMacOS) { "orca-app" } else { "orca-app.exe" }
    $srcBin = Join-Path $root "target/release/$binName"
    if (-not (Test-Path $srcBin)) {
        throw "Expected release binary not found at $srcBin"
    }
    Copy-Item -LiteralPath $srcBin -Destination (Join-Path $stagingDir $binName) -Force

    foreach ($sidecar in @("ffmpeg.exe", "ffplay.exe", "yt-dlp.exe", "ffmpeg", "ffplay", "yt-dlp")) {
        $cand = Join-Path $root "target/release/$sidecar"
        if (Test-Path $cand) {
            Copy-Item -LiteralPath $cand -Destination (Join-Path $stagingDir $sidecar) -Force
        }
    }

    $iconSrc = Join-Path $root "crates/orca-app/assets/icon.ico"
    if (Test-Path $iconSrc) {
        Copy-Item -LiteralPath $iconSrc -Destination (Join-Path $stagingDir "icon.ico") -Force
    }

    $logosSrc = Join-Path $root "crates/orca-app/assets/symbol-icons"
    if (Test-Path $logosSrc) {
        Copy-Item -LiteralPath $logosSrc -Destination (Join-Path $stagingDir "symbol-icons") -Recurse -Force
    }

    $notes = @(
        "ORCA Enterprise Native Release (egui) v$cleanVersion",
        "====================================================",
        "Binary: $binName",
        "Zero-Python runtime: No Python worker or WebView required.",
        "Optional sidecars included when staged: ffmpeg, ffplay, yt-dlp.",
        "Legacy DB takeover mode: launch with ORCA_DB_TAKEOVER=1 to back up pia-terminal.db (.pre-egui.bak) and open it directly."
    ) -join "`r`n"
    Set-Content -LiteralPath (Join-Path $stagingDir "README-RELEASE.txt") -Value $notes -Encoding UTF8

    if (-not $CreateZip -and -not $CreateInstaller) {
        Copy-Item -Path (Join-Path $stagingDir "*") -Destination $resolvedOut -Force
    }

    if ($CreateZip) {
        $zipName = "ORCA-Enterprise_${cleanVersion}_windows-x86_64-portable.zip"
        $zipPath = Join-Path $resolvedOut $zipName
        if (Test-Path $zipPath) {
            Remove-Item -LiteralPath $zipPath -Force
        }
        Compress-Archive -Path (Join-Path $stagingDir "*") -DestinationPath $zipPath -Force
        Write-Host "Created portable archive: $zipPath"
    }

    if ($CreateInstaller) {
        $makensis = $null
        $cmd = Get-Command makensis -ErrorAction SilentlyContinue
        if ($cmd) {
            $makensis = $cmd.Source
        } else {
            foreach ($candPath in @(
                "C:\Program Files (x86)\NSIS\makensis.exe",
                "C:\Program Files\NSIS\makensis.exe",
                "C:\ProgramData\chocolatey\bin\makensis.exe"
            )) {
                if (Test-Path $candPath) {
                    $makensis = $candPath
                    break
                }
            }
        }
        if (-not $makensis) {
            throw "makensis.exe not found in PATH or Program Files; install NSIS to build Windows installer."
        }

        $nsiScript = Join-Path $PSScriptRoot "packaging/orca-native.nsi"
        $installerName = "ORCA-Enterprise_${cleanVersion}_x64-setup.exe"
        $installerPath = Join-Path $resolvedOut $installerName
        $stagedIcon = Join-Path $stagingDir "icon.ico"
        if (-not (Test-Path $stagedIcon)) {
            throw "Expected staged icon.ico at $stagedIcon"
        }

        Write-Host "Building NSIS installer $installerName..."
        & $makensis `
            "/DPRODUCT_VERSION=$cleanVersion" `
            "/DSTAGE_DIR=$stagingDir" `
            "/DICON_PATH=$stagedIcon" `
            "/DOUT_FILE=$installerPath" `
            $nsiScript
        if ($LASTEXITCODE -ne 0) {
            throw "makensis failed with exit code $LASTEXITCODE"
        }
        Write-Host "Created NSIS installer: $installerPath"
    }

    if ($GenerateChecksums) {
        $sumLines = New-Object System.Collections.Generic.List[string]
        $artifacts = Get-ChildItem -LiteralPath $resolvedOut -File |
            Where-Object { $_.Extension -in ".exe", ".zip" } |
            Sort-Object Name
        foreach ($file in $artifacts) {
            $hash = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
            $sumLines.Add("$hash  $($file.Name)")
        }
        $sumPath = Join-Path $resolvedOut "SHA256SUMS.txt"
        Set-Content -LiteralPath $sumPath -Value $sumLines -Encoding UTF8
        Write-Host "Wrote SHA-256 checksums to $sumPath"
    }

    Write-Host "Staged native release artifacts in $resolvedOut"
} finally {
    Pop-Location
}
