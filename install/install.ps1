# Installs crew (the app and the CLI next to it) on Windows (ADR 0012 section 3.5):
#
#   powershell -ExecutionPolicy Bypass -c "irm https://github.com/singlebase-us/crew/releases/latest/download/install.ps1 | iex"
#
# Options (when run as a file): -Version <x.y.z>, -InstallDir <dir>,
# -NoModifyPath, -WaitPid <pid>, -Relaunch, -DryRun.
# No param block on purpose: `irm | iex` cannot take one, so $args is read by
# hand. CREW_RELEASES_URL replaces https://github.com/singlebase-us/crew/releases
# (https:// and file:// only).
# Stops no process: crew.exe, crew-desktop.exe and WebView2Loader.dll are all
# renamed to <name>.<old version>.old first (the version comes from crew-desktop.exe;
# crew.exe has no version resource). A running exe or loaded dll can be
# renamed, not overwritten; the renamed files are the rollback. Then the new
# setup.exe is run. Exit: 0 installed, 1 refused (checksum, unsupported), 2 usage,
# 3 download or setup failed. Under `irm | iex` failures throw instead of exiting.

& {
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$opts = @{ Version = ""; InstallDir = ""; NoModifyPath = $false; WaitPid = 0; Relaunch = $false; DryRun = $false }

$asFile = [bool]$PSCommandPath
$stamp = Get-Date -Format "yyyyMMdd-HHmmss"
$log = Join-Path ([IO.Path]::GetTempPath()) "crew-update-$stamp.log"
function Note($msg) { Add-Content -Path $log -Value "$(Get-Date -Format o) $msg" -ErrorAction SilentlyContinue }

function Fail($code, $why, $hint) {
    $e = New-Object System.Exception "crew-install: $why`nhint: $hint"
    $e.Data["code"] = $code
    throw $e
}

# Pairs of (original, renamed) made so far, so a failure can put the old files back.
$renamed = New-Object System.Collections.ArrayList
function Restore() {
    foreach ($p in $renamed) {
        try {
            # Without the backup there is nothing to put back: keep what is there.
            if (-not (Test-Path -LiteralPath $p.Old)) { Note "no backup for $($p.Original), left as is"; continue }
            if (Test-Path -LiteralPath $p.Original) { Remove-Item -LiteralPath $p.Original -Force -ErrorAction SilentlyContinue }
            Move-Item -LiteralPath $p.Old -Destination $p.Original -Force
            Note "restored $($p.Original)"
        } catch { Note "could not restore $($p.Original): $_" }
    }
    $renamed.Clear()
}

$tmp = $null
$installDir = $null
$failed = $null
try {
    $installDir = Join-Path $env:LOCALAPPDATA "Programs\crew"
    $rest = @($args)
    for ($i = 0; $i -lt $rest.Count; $i++) {
        $name = ([string]$rest[$i]).TrimStart("-")
        $needsValue = $name -match '^(?i:version|installdir|waitpid)$'
        if ($needsValue -and ($i + 1 -ge $rest.Count)) { Fail 2 "-$name needs a value" "for example -Version 0.1.0, -InstallDir C:\crew, -WaitPid 1234" }
        switch -Regex ($name) {
            "^(?i:version)$"      { $i++; $opts.Version = [string]$rest[$i] }
            "^(?i:installdir)$"   { $i++; $opts.InstallDir = [string]$rest[$i] }
            "^(?i:waitpid)$"      { $i++; $n = 0; if (-not [int]::TryParse([string]$rest[$i], [ref]$n) -or $n -lt 0) { Fail 2 "-WaitPid needs a process id, got $($rest[$i])" "for example -WaitPid 1234" }; $opts.WaitPid = $n }
            "^(?i:nomodifypath)$" { $opts.NoModifyPath = $true }
            "^(?i:relaunch)$"     { $opts.Relaunch = $true }
            "^(?i:dryrun)$"       { $opts.DryRun = $true }
            default { Fail 2 "unknown option: $($rest[$i])" "supported options: -Version <x.y.z>, -InstallDir <dir>, -NoModifyPath, -WaitPid <pid>, -Relaunch, -DryRun" }
        }
    }
    if ($opts.Version -and $opts.Version -notmatch '^\d+\.\d+\.\d+$') {
        Fail 2 "not a version number: $($opts.Version)" "use three numbers, for example -Version 0.1.0"
    }
    $arch = if ($env:PROCESSOR_ARCHITEW6432) { $env:PROCESSOR_ARCHITEW6432 } else { $env:PROCESSOR_ARCHITECTURE }
    if ($arch -eq "ARM64") { Write-Host "ARM64 Windows runs the x64 build through emulation." }
    elseif ($arch -ne "AMD64") { Fail 1 "no build for $arch Windows (supported: windows x86_64)" "build from source: cargo install --git https://github.com/singlebase-us/crew --locked crew-rs" }

    $curl = Join-Path $env:SystemRoot "System32\curl.exe"
    if (-not (Test-Path -LiteralPath $curl)) { Fail 3 "curl.exe is missing" "Windows 10 1803 or newer ships it in System32" }

    $prefix = if ($env:CREW_RELEASES_URL) { $env:CREW_RELEASES_URL.TrimEnd("/") } else { "https://github.com/singlebase-us/crew/releases" }
    $proto = if ($prefix.StartsWith("https://")) { "=https" } elseif ($prefix.StartsWith("file://")) { "=file" } else {
        Fail 1 "CREW_RELEASES_URL must start with https:// or file:// (got $prefix)" "remove CREW_RELEASES_URL to use the official releases"
    }
    $base = if ($opts.Version) { "$prefix/download/v$($opts.Version)" } else { "$prefix/latest/download" }

    if ($opts.InstallDir) { $installDir = $opts.InstallDir }
    $installDir = [IO.Path]::GetFullPath($installDir)

    $tmp = Join-Path ([IO.Path]::GetTempPath()) ("crew-install-" + [Guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Force $tmp | Out-Null

    function Fetch($url, $out, $seconds) {
        $code = & $curl -sS -L --proto $proto --proto-redir $proto --max-time $seconds -o $out -w '%{http_code}' $url
        if ($LASTEXITCODE) { Fail 3 "cannot download $url (curl exit $LASTEXITCODE)" "check the network or proxy, then run this script again" }
        if ($code -match '^[45]') { Fail 3 "cannot download $url (HTTP $code)" "the release is not public yet, or the version does not exist" }
    }

    Write-Host "Reading $base/crew-release.json"
    Fetch "$base/crew-release.json" "$tmp\crew-release.json" 20
    $m = Get-Content -Raw -LiteralPath "$tmp\crew-release.json" | ConvertFrom-Json
    if ($m.schema -ne 1) {
        Fail 1 "the release manifest has schema $($m.schema), this script reads schema 1" "install again with the newest script: powershell -ExecutionPolicy Bypass -c `"irm https://github.com/singlebase-us/crew/releases/latest/download/install.ps1 | iex`""
    }
    $ver = [string]$m.version
    if ($opts.Version -and $ver -ne $opts.Version) { Fail 3 "the manifest at $base says version $ver, not $($opts.Version)" "run this script again, or report it at https://github.com/singlebase-us/crew/issues" }
    $asset = $m.assets | Where-Object { $_.kind -eq "app" -and $_.os -eq "windows" -and $_.arch -eq "x86_64" } | Select-Object -First 1
    if (-not $asset) {
        Fail 1 "crew $ver has no Windows x64 app" "build from source: cargo install --git https://github.com/singlebase-us/crew --locked crew-rs"
    }
    $base = "$prefix/download/v$ver"
    $url = "$base/$($asset.name)"

    if ($opts.DryRun) {
        Write-Host "crew $ver"
        Write-Host "asset: $($asset.name)"
        Write-Host "url: $url"
        Write-Host "sha256: $($asset.sha256)"
        Write-Host "install dir: $installDir"
        Write-Host "path: $(if ($opts.NoModifyPath) { 'unchanged' } else { 'add the install dir to the user PATH' })"
        Write-Host "dry run: nothing was downloaded or changed"
        return
    }

    Write-Host "Downloading $($asset.name)"
    $setup = Join-Path $tmp $asset.name
    Fetch $url $setup 600
    # .NET, not Get-FileHash: that one fails when PowerShell 7 starts 5.1.
    $stream = [IO.File]::OpenRead($setup)
    try { $got = -join ([Security.Cryptography.SHA256]::Create().ComputeHash($stream) | ForEach-Object { $_.ToString("x2") }) } finally { $stream.Close() }
    if ($got -ne ([string]$asset.sha256).ToLowerInvariant()) {
        Fail 1 "checksum mismatch for $($asset.name) (expected $($asset.sha256), got $got); nothing was installed" "run this script again; if it keeps failing the download is damaged or was tampered with"
    }

    if ($opts.WaitPid -gt 0) {
        Write-Host "Waiting for process $($opts.WaitPid) to exit"
        Wait-Process -Id $opts.WaitPid -Timeout 60 -ErrorAction SilentlyContinue
    }

    # Every payload file is renamed, busy or not: a running exe (and the DLL it has loaded) can be
    # renamed but not overwritten, and the renamed files are the backup a failed setup is rolled back to.
    if (Test-Path -LiteralPath $installDir) {
        Get-ChildItem -LiteralPath $installDir -Filter "*.*.old" -File -ErrorAction SilentlyContinue |
            ForEach-Object { Remove-Item -LiteralPath $_.FullName -Force -ErrorAction SilentlyContinue }
        # crew-desktop.exe has a version resource, crew.exe does not.
        $appExe = Join-Path $installDir "crew-desktop.exe"
        $old = if (Test-Path -LiteralPath $appExe) { [string](Get-Item -LiteralPath $appExe).VersionInfo.FileVersion } else { "" }
        $old = if ($old -match '^\d+\.\d+\.\d+') { $Matches[0] } else { "old" }
        foreach ($name in "crew.exe", "crew-desktop.exe", "WebView2Loader.dll") {
            $path = Join-Path $installDir $name
            if (-not (Test-Path -LiteralPath $path)) { continue }
            $dest = "$path.$old.old"
            if (Test-Path -LiteralPath $dest) { $dest = "$path.$old.$stamp.old" }
            try { Move-Item -LiteralPath $path -Destination $dest } catch {
                Restore
                Fail 1 "cannot rename $path ($($_.Exception.Message))" "quit the crew app and the employees' agents, then run this script again"
            }
            [void]$renamed.Add(@{ Original = $path; Old = $dest })
            Note "renamed $path to $dest"
        }
    }

    Write-Host "Running setup into $installDir"
    # /D must be the last argument and takes no quotes.
    $p = Start-Process -FilePath $setup -ArgumentList @("/S", "/D=$installDir") -Wait -PassThru
    Note "setup exit $($p.ExitCode)"
    if ($p.ExitCode -ne 0) {
        Restore
        Fail 3 "setup.exe exited with $($p.ExitCode)" "the old files were put back; the log is $log"
    }
    $exe = Join-Path $installDir "crew.exe"
    $out = ""
    if (Test-Path -LiteralPath $exe) {
        # A crew that writes to stderr or cannot start must reach the check below, not abort with "Stop".
        $ErrorActionPreference = "Continue"
        try { $out = (& $exe --version 2>$null | Out-String).Trim() } catch { $out = "" }
        $ErrorActionPreference = "Stop"
    }
    if (-not $out.StartsWith("crew $ver")) {
        Restore
        Fail 3 "the installed crew.exe does not run (--version printed: $(if ($out) { $out } else { 'nothing' }))" "the old files were put back; the log is $log"
    }
    Write-Host "Installed $out to $installDir"
    # The old files go if they can; one a running process still holds goes on the next install.
    foreach ($p in $renamed) { Remove-Item -LiteralPath $p.Old -Force -ErrorAction SilentlyContinue }
    # Installed: from here on nothing is rolled back, a PATH problem is only a warning.
    $renamed.Clear()

    if (-not $opts.NoModifyPath) {
        try {
            # The raw user PATH, so %VARIABLES% in it stay unexpanded and keep their type.
            $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey("Environment", $true)
            $raw = [string]$key.GetValue("Path", "", [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
            $listed = $raw -split ";" | Where-Object { $_.Trim().TrimEnd("\") -ieq $installDir.TrimEnd("\") }
            if (-not $listed) {
                $kind = if ($key.GetValueNames() -contains "Path") { $key.GetValueKind("Path") } else { [Microsoft.Win32.RegistryValueKind]::ExpandString }
                $key.SetValue("Path", $(if ($raw) { "$($raw.TrimEnd(';'));$installDir" } else { $installDir }), $kind)
                # Setting any user variable tells running programs the environment changed.
                [Environment]::SetEnvironmentVariable("CREW_INSTALLING", "1", "User")
                [Environment]::SetEnvironmentVariable("CREW_INSTALLING", $null, "User")
                Write-Host "Added $installDir to your PATH. Terminals that are already open need to be reopened."
            }
            $key.Close()
            if (($env:Path -split ";") -notcontains $installDir) { $env:Path += ";$installDir" }
        } catch {
            Note "PATH not updated: $($_.Exception.Message)"
            Write-Warning "crew is installed, but $installDir could not be added to your PATH ($($_.Exception.Message)); add it yourself to run crew from any terminal"
        }
    }
    if (-not (Get-Command hc -ErrorAction SilentlyContinue)) {
        Write-Host "hc (the terminal manager crew runs agents in) was not found; the crew app offers to install it."
    }
} catch {
    $failed = $_
    Note "failed: $($_.Exception.Message)"
    # Whatever failed after the renames (setup that cannot even start, say), the old files come back.
    if ($renamed.Count) { Restore }
} finally {
    if ($tmp) { Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue }
}

if ($opts.Relaunch -and $installDir) {
    $desktop = Join-Path $installDir "crew-desktop.exe"
    if ($failed) {
        try {
            Add-Type -AssemblyName System.Windows.Forms
            [void][Windows.Forms.MessageBox]::Show("crew was not updated: $($failed.Exception.Message)`nLog: $log", "crew update")
        } catch { Note "could not show the message box: $_" }
    }
    try { Start-Process -FilePath $desktop } catch { Note "could not relaunch ${desktop}: $_" }
}

if ($failed) {
    $code = $failed.Exception.Data["code"]
    if (-not $code) { $code = 3 }
    if ($asFile) {
        [Console]::Error.WriteLine($failed.Exception.Message)
        exit $code
    }
    throw $failed.Exception
}
} @args
