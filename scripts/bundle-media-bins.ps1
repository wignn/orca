param(
    [string]$OutDir = "target/release",
    [switch]$Force
)

$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$root = Split-Path -Parent $PSScriptRoot
if ([System.IO.Path]::IsPathRooted($OutDir)) {
    $resolvedOut = $OutDir
} else {
    $resolvedOut = Join-Path $root $OutDir
}
New-Item -ItemType Directory -Force $resolvedOut | Out-Null

function Get-Sha256Hex {
    param([string]$FilePath)
    return (Get-FileHash -Path $FilePath -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Get-RemoteUtf8Text {
    param([string]$Uri)
    $resp = Invoke-WebRequest -Uri $Uri -UseBasicParsing
    $text = $null
    if ($resp.Content -is [byte[]]) {
        $text = [System.Text.Encoding]::UTF8.GetString($resp.Content)
    } elseif ($resp.Content -is [string]) {
        $text = $resp.Content
    } elseif ($resp.RawContentStream -and $resp.RawContentStream.Length -gt 0) {
        $resp.RawContentStream.Position = 0
        $reader = New-Object System.IO.StreamReader($resp.RawContentStream, [System.Text.Encoding]::UTF8)
        try {
            $text = $reader.ReadToEnd()
        } finally {
            $reader.Dispose()
        }
    } else {
        $text = [string]$resp.Content
    }
    if ($null -eq $text) {
        return ""
    }
    return $text.TrimStart([char]0xFEFF)
}

function Parse-Sha256Entry {
    param(
        [string]$Text,
        [string]$AssetName = ""
    )
    foreach ($line in ($Text -split "`r?`n")) {
        $trimmed = $line.Trim()
        if (-not $trimmed) { continue }
        $parts = $trimmed -split '\s+'
        if ([string]::IsNullOrEmpty($AssetName)) {
            if ($parts.Length -ge 1 -and $parts[0] -match '^[0-9a-fA-F]{64}$') {
                return $parts[0].ToLowerInvariant()
            }
            return $null
        } elseif ($parts.Length -ge 2) {
            $hash = $parts[0]
            $file = $parts[1].TrimStart('*') -replace '^\./', ''
            if ($hash -match '^[0-9a-fA-F]{64}$' -and $file -eq $AssetName) {
                return $hash.ToLowerInvariant()
            }
        }
    }
    return $null
}

$workDir = Join-Path ([System.IO.Path]::GetTempPath()) ("orca-media-bundle-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force $workDir | Out-Null

try {
    $ytdlpOut = Join-Path $resolvedOut "yt-dlp.exe"
    if ($Force -or -not (Test-Path $ytdlpOut)) {
        Write-Host "Fetching official yt-dlp SHA2-256SUMS..."
        $sumsUrl = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS"
        $sumsText = Get-RemoteUtf8Text -Uri $sumsUrl
        $expectedYtdlp = Parse-Sha256Entry -Text $sumsText -AssetName "yt-dlp.exe"
        if (-not $expectedYtdlp) {
            throw "Official SHA2-256SUMS missing entry for yt-dlp.exe"
        }

        $ytdlpTmp = Join-Path $workDir "yt-dlp.exe"
        Write-Host "Downloading yt-dlp.exe..."
        Invoke-WebRequest -Uri "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe" -OutFile $ytdlpTmp -UseBasicParsing
        $actualYtdlp = Get-Sha256Hex -FilePath $ytdlpTmp
        if ($actualYtdlp -ne $expectedYtdlp) {
            throw "yt-dlp.exe SHA-256 mismatch (expected $expectedYtdlp, got $actualYtdlp)"
        }
        Move-Item -LiteralPath $ytdlpTmp -Destination $ytdlpOut -Force
    }

    $ffmpegOut = Join-Path $resolvedOut "ffmpeg.exe"
    $ffplayOut = Join-Path $resolvedOut "ffplay.exe"
    if ($Force -or -not ((Test-Path $ffmpegOut) -and (Test-Path $ffplayOut))) {
        $zipTmp = Join-Path $workDir "ffmpeg.zip"
        $verified = $false

        $mirrors = @(
            @{
                Name = "gyan.dev release essentials"
                ZipUrl = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip"
                SumUrl = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip.sha256"
                Asset = ""
            },
            @{
                Name = "yt-dlp/FFmpeg-Builds win64-gpl"
                ZipUrl = "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/ffmpeg-master-latest-win64-gpl.zip"
                SumUrl = "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/checksums.sha256"
                Asset = "ffmpeg-master-latest-win64-gpl.zip"
            }
        )

        foreach ($m in $mirrors) {
            try {
                Write-Host "Downloading FFmpeg ($($m.Name))..."
                Invoke-WebRequest -Uri $m.ZipUrl -OutFile $zipTmp -UseBasicParsing
                $sumText = Get-RemoteUtf8Text -Uri $m.SumUrl
                $expectedZip = Parse-Sha256Entry -Text $sumText -AssetName $m.Asset
                if (-not $expectedZip) {
                    throw "SHA-256 checksum missing for $($m.ZipUrl)"
                }
                $actualZip = Get-Sha256Hex -FilePath $zipTmp
                if ($actualZip -ne $expectedZip) {
                    throw "FFmpeg SHA-256 mismatch (expected $expectedZip, got $actualZip)"
                }
                $verified = $true
                break
            } catch {
                Write-Warning "Mirror '$($m.Name)' failed: $($_.Exception.Message)"
                if (Test-Path $zipTmp) { Remove-Item -LiteralPath $zipTmp -Force }
            }
        }

        if (-not $verified) {
            throw "All FFmpeg mirrors failed SHA-256 verification"
        }

        Add-Type -AssemblyName System.IO.Compression.FileSystem
        $archive = [System.IO.Compression.ZipFile]::OpenRead($zipTmp)
        try {
            foreach ($targetName in @("ffmpeg.exe", "ffplay.exe")) {
                $entry = $archive.Entries | Where-Object {
                    (-not $_.FullName.EndsWith("/")) -and ([System.IO.Path]::GetFileName($_.FullName) -ieq $targetName)
                } | Select-Object -First 1
                if (-not $entry) {
                    throw "FFmpeg archive missing $targetName"
                }
                $destPath = Join-Path $resolvedOut $targetName
                $extractTmp = Join-Path $workDir "$targetName.tmp"
                [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $extractTmp, $true)
                Move-Item -LiteralPath $extractTmp -Destination $destPath -Force
            }
        } finally {
            $archive.Dispose()
        }
    }

    foreach ($binName in @("ffmpeg.exe", "ffplay.exe", "yt-dlp.exe")) {
        $p = Join-Path $resolvedOut $binName
        if (Test-Path $p) {
            $mb = [Math]::Round((Get-Item $p).Length / 1MB, 2)
            Write-Host "Bundled ${binName}: $p (${mb} MB)"
        }
    }
} finally {
    if (Test-Path $workDir) {
        Remove-Item -LiteralPath $workDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
