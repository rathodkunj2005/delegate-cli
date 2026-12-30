# Installs or updates delegate on Windows, for this user only.
#   $env:DELEGATE_BIN      where to put it (default %LOCALAPPDATA%\Programs\delegate)
#   $env:DELEGATE_VERSION  a tag such as v0.2.0 (default: the newest)
#   $env:DELEGATE_FROM     a folder that already holds the downloads
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    $repo = 'rathodkunj2005/delegate-cli'
    $bin = if ($env:DELEGATE_BIN) { $env:DELEGATE_BIN } else { Join-Path $env:LOCALAPPDATA 'Programs\delegate' }
    # Windows on ARM runs this build too.
    $file = 'delegate-windows-x64.zip'
    $work = Join-Path ([IO.Path]::GetTempPath()) ([Guid]::NewGuid())
    New-Item -ItemType Directory $work | Out-Null

    function Fetch($name) {
        $to = Join-Path $work $name
        if ($env:DELEGATE_FROM) { Copy-Item (Join-Path $env:DELEGATE_FROM $name) $to; return }
        $page = if ($env:DELEGATE_VERSION) { "download/$env:DELEGATE_VERSION" } else { 'latest/download' }
        try { Invoke-WebRequest -UseBasicParsing "https://github.com/$repo/releases/$page/$name" -OutFile $to; return } catch { }
        # While the repository is private, only a signed-in gh can read it.
        if (-not (Get-Command gh -ErrorAction SilentlyContinue)) { throw "The download needs GitHub's gh command. Run: winget install GitHub.cli, then gh auth login" }
        $tag = @(); if ($env:DELEGATE_VERSION) { $tag = @($env:DELEGATE_VERSION) }
        gh release download @tag --repo $repo --pattern $name --dir $work --clobber
        if ($LASTEXITCODE -ne 0) { throw "$name could not be downloaded. Is gh signed in with access to $repo?" }
    }

    try {
        Write-Host "Downloading $file"
        Fetch $file
        Fetch 'SHA256SUMS'
        $line = Get-Content (Join-Path $work 'SHA256SUMS') | Where-Object { ($_ -split '\s+')[1] -eq $file }
        $got = (Get-FileHash (Join-Path $work $file) -Algorithm SHA256).Hash
        if (-not $line -or ($line -split '\s+')[0] -ne $got) { throw 'The download does not match its checksum. Nothing was installed.' }
        Expand-Archive (Join-Path $work $file) $work -Force

        New-Item -ItemType Directory $bin -Force | Out-Null
        $program = Join-Path $bin 'delegate.exe'
        # A running program cannot be replaced, but it can be moved aside.
        Get-ChildItem $bin -Filter 'delegate.old-*.exe' | Remove-Item -ErrorAction SilentlyContinue
        if (Test-Path $program) { Move-Item $program (Join-Path $bin "delegate.old-$([Guid]::NewGuid()).exe") }
        Move-Item (Join-Path $work 'delegate.exe') $program

        # The background service still runs the old program. Agents keep working while it restarts.
        if (Get-ChildItem $bin -Filter 'delegate.old-*.exe') { try { & $program shutdown 2>&1 | Out-Null } catch { } }

        $path = [Environment]::GetEnvironmentVariable('Path', 'User')
        if (($path -split ';') -notcontains $bin) {
            [Environment]::SetEnvironmentVariable('Path', ((@($path -split ';') + $bin | Where-Object { $_ }) -join ';'), 'User')
        }
        if (($env:Path -split ';') -notcontains $bin) { $env:Path = "$env:Path;$bin" }
        Write-Host "Installed $(& $program version) as $program"
        Write-Host 'Run: delegate'
    } finally { Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue }
}
