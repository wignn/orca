param(
    [string]$Python = "python",
    [string]$Target = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$venv = Join-Path $env:LOCALAPPDATA "Temp\opencode\orca-enterprise-sidecar-venv"
$venvPython = Join-Path $venv "Scripts\python.exe"
if (-not (Test-Path (Join-Path $venv "Scripts\pip.exe"))) {
    & $Python -m venv $venv
    if ($LASTEXITCODE -ne 0) { throw "Failed to create Python build environment" }
}

$project = (Join-Path $root "python") + "[treasury]"
& $venvPython -m pip install --disable-pip-version-check -e $project "pyinstaller>=6.11,<7"
if ($LASTEXITCODE -ne 0) { throw "Python sidecar dependencies failed to install" }

if (-not $Target) {
    $Target = (& rustc --print host-tuple).Trim()
    if ($LASTEXITCODE -ne 0) { throw "Cannot determine Rust target triple" }
}
if ($Target -notmatch '^[a-zA-Z0-9_-]+$') { throw "Invalid target triple: $Target" }
if ($Target -notlike "*-pc-windows-*") { throw "This build script currently supports Windows targets only" }
$hostTarget = (& rustc --print host-tuple).Trim()
if ($Target -ne $hostTarget) { throw "Sidecar cross-compilation is unsupported ($Target vs $hostTarget)" }

$output = Join-Path $root "src-tauri\binaries"
$work = Join-Path $env:LOCALAPPDATA "Temp\opencode\orca-enterprise-sidecar-build"
$stage = Join-Path $work "dist"
New-Item -ItemType Directory -Force $output,$stage | Out-Null
& $venvPython -m PyInstaller --noconfirm --clean --onefile --noconsole `
    --name "orca-market-worker-$Target" `
    --paths (Join-Path $root "python") `
    --distpath $stage --workpath (Join-Path $work "work") `
    --specpath $work `
    (Join-Path $root "python\worker_entry.py")
if ($LASTEXITCODE -ne 0) { throw "PyInstaller failed" }

$binary = Join-Path $stage "orca-market-worker-$Target.exe"
if (-not (Test-Path $binary)) { throw "Sidecar binary not found: $binary" }
$probeInput = Join-Path $work "ping.jsonl"
$probeOutput = Join-Path $work "pong.jsonl"
[System.IO.File]::WriteAllText($probeInput, "{`"id`":1,`"method`":`"ping`",`"params`":{}}`n", (New-Object System.Text.UTF8Encoding $false))
$process = Start-Process -FilePath $binary -NoNewWindow -PassThru -Wait -RedirectStandardInput $probeInput -RedirectStandardOutput $probeOutput
$probe = Get-Content -Raw $probeOutput
if ($process.ExitCode -ne 0 -or $probe -notmatch '"ok"\s*:\s*true') { throw "Sidecar ping failed: $probe" }
$destination = Join-Path $output "orca-market-worker-$Target.exe"
try {
    Copy-Item -LiteralPath $binary -Destination $destination -Force
} catch {
    throw "Cannot update sidecar: stop the running Orca Enterprise debug app, then rebuild. $($_.Exception.Message)"
}
Write-Host "Sidecar ready: $destination"
