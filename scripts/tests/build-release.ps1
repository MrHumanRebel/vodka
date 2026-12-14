# Run with Windows PowerShell and Python 3.10+. No Cargo, DXC, NSIS or network required.
$ErrorActionPreference = 'Stop'
$temp = [IO.Path]::GetTempPath()
$fixture = Join-Path $temp ('vodka-package-[local]-' + [guid]::NewGuid().ToString('N'))
$packager = Join-Path $fixture 'scripts\build-release.ps1'
$mirror = Join-Path $PSScriptRoot '..\publish-mirror.ps1'
$mirrorArgs = @{ Tag = 'v1.2.3'; Dist = Join-Path $fixture 'dist'; CheckAssets = $true }
$target = Join-Path $fixture 'target'

function Set-FixtureFile([string]$Name, [string]$Content) {
    $path = Join-Path $fixture $Name
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($path))
    [IO.File]::WriteAllText($path, $Content)
}

# No commits needed. Leave status to Git so the test exercises its real porcelain output.
function git {
    if ($args[2] -eq 'rev-parse') { return 'a' * 40 }
    & git.exe @args
}

function Assert-MirrorFailure([string]$Pattern) {
    try {
        & $mirror @mirrorArgs
    } catch {
        if ($_.Exception.Message -notmatch $Pattern) { throw }
        return
    }
    throw "Expected mirror asset validation to fail with '$Pattern'."
}

function Assert-PackageFailure([string]$Pattern) {
    try {
        & $packager -TargetDir $target -SkipBuild -SkipInstaller
    } catch {
        if ($_.Exception.Message -notmatch $Pattern) { throw }
        return
    }
    throw "Expected packaging to fail with '$Pattern'."
}

try {
    [void][IO.Directory]::CreateDirectory((Split-Path -Parent $packager))
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot '..\build-release.ps1') -Destination $packager
    foreach ($file in @('LICENSE', 'README.md', 'scripts/get-runtimes.ps1', 'crates/larp-ultrawide/CREDITS.txt',
        'crates/larp-gpu/d3d12ma/LICENSE.txt', 'crates/larp-gpu/d3d12ma/NOTICES.txt')) {
        Set-FixtureFile $file 'fixture'
    }
    $package = 'name = "larp-launcher"' + "`n" + 'version = "1.2.3"'
    $lock = 'launcher/src-tauri/Cargo.lock'
    Set-FixtureFile 'launcher/src-tauri/Cargo.toml' "[package]`n$package"
    Set-FixtureFile $lock "version = 4`n[[package]]`n$package"
    Set-FixtureFile 'launcher/package.json' '{"version":"1.2.3"}'
    Set-FixtureFile 'launcher/src-tauri/tauri.conf.json' '{"version":"1.2.3"}'
    Set-FixtureFile 'CHANGELOG.md' "## Unreleased`n## 1.2.3 - Example"
    $linux = @('linux/setup.sh', 'linux/run.sh', 'linux/common.sh', 'linux/README.md')
    foreach ($file in $linux) { Set-FixtureFile $file 'fixture' }
    Set-FixtureFile 'linux/build.sh' 'source only'
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot '..\..\linux\package.py') -Destination (Join-Path $fixture 'linux\package.py')
    $rust = 'crates/larp-gpu/src/retired_shaders.rs'
    $list = 'const RETIRED: &[&str] = &['
    Set-FixtureFile $rust ($list + " // ignored`n" + '"aaaaaaaaaaaaaaaa.pixel",];')
    $shadow = '191ecaed66eea3b1.compute'
    $odName = "shader-replace/nvidia-od/$shadow.dxil"
    foreach ($shader in 'aaaaaaaaaaaaaaaa.pixel', 'bbbbbbbbbbbbbbbb.compute', $shadow) {
        Set-FixtureFile "shaders/replace/$shader.hlsl" 'fixture'
        Set-FixtureFile "target/shader-replace/$shader.dxil" ('0' * 32)
    }
    $sidecars = foreach ($suffix in 'cbvs', 'srvs', 'tsrvs', 'tuavs') {
        $name = "bbbbbbbbbbbbbbbb.compute.$suffix"
        Set-FixtureFile "shaders/replace/$name" $suffix
        Set-FixtureFile "target/shader-replace/$name" $suffix
        "shader-replace/$name"
    }
    Set-FixtureFile "target/$odName" ('2' * 32)
    Set-FixtureFile 'target/shader-replace/nvidia-od/bbbbbbbbbbbbbbbb.compute.dxil' 'unrelated'
    $id = 'VODKA-BUILD-ID:aaaaaaaaaaaa-20260101000000;'
    Set-FixtureFile 'target/x86_64-pc-windows-msvc/release/vodka.exe' $id
    Set-FixtureFile 'target/launcher/release/larp-launcher.exe' $id
    $native = Join-Path $target 'linux launcher'
    $header = [byte[]]::new(64)
    $header[0] = 127
    [Text.Encoding]::ASCII.GetBytes('ELF').CopyTo($header, 1)
    $header[4] = 2
    $header[5] = 1
    $header[6] = 1
    $header[16] = 3
    $header[18] = 62
    $stamp = $id + 'VODKA-SOURCE:' + ('a' * 40) + ':1.2.3;'
    $elf = [byte[]]($header + [Text.Encoding]::ASCII.GetBytes($stamp))
    [IO.File]::WriteAllBytes($native, $elf)
    $linuxBuild = @{ LinuxLauncher = $native; LinuxLauncherSha256 = (Get-FileHash -LiteralPath $native).Hash }
    & git.exe init --quiet $fixture
    if ($LASTEXITCODE) { throw 'Fixture git init failed.' }
    # Ignore only the baseline files and outputs. New inputs must remain visible.
    $baseline = Get-ChildItem -LiteralPath $fixture -Recurse -File |
        ForEach-Object { $_.FullName.Substring($fixture.Length).Replace('\', '/') }
    Set-FixtureFile '.git/info/exclude' (($baseline + '/dist/') -join "`n")
    foreach ($i in 1..7) { Set-FixtureFile "launcher/src-tauri/icons/icon-$i.png" 'draft' }
    Set-FixtureFile 'dist/VODKA-Setup.exe' 'old installer'
    Set-FixtureFile 'dist/vodka-win64.zip' 'old zip'
    Set-FixtureFile 'dist/vodka-win64/README.md' 'old folder'
    $setup = Join-Path $fixture 'dist\VODKA-Setup.exe'
    $zip = Join-Path $fixture 'dist\vodka-win64.zip'
    # A missing installer tool must be diagnosed before checking an absent
    # binary, even in a checkout whose name contains wildcard characters.
    $oldNsis = $env:MAKENSIS
    try {
        $env:MAKENSIS = 'missing-' + [guid]::NewGuid().ToString('N') + '.exe'
        try {
            & $packager -TargetDir (Join-Path $fixture 'missing') -SkipBuild
            throw 'Expected the installer preflight to fail.'
        } catch {
            if ($_.Exception.Message -notmatch 'MAKENSIS points to') { throw }
        }
    } finally {
        if ($null -eq $oldNsis) { Remove-Item -LiteralPath Env:MAKENSIS -ErrorAction SilentlyContinue }
        else { $env:MAKENSIS = $oldNsis }
    }

    $handle = [IO.File]::Open($setup, 'Open', 'Read', 'None')
    try { Assert-PackageFailure 'VODKA-Setup\.exe' } finally { $handle.Dispose() }
    if ([IO.File]::ReadAllText($zip) -ne 'old zip') { throw 'Published zip with locked installer.' }
    if ([IO.File]::ReadAllText((Join-Path $fixture 'dist\vodka-win64\README.md')) -ne 'old folder') {
        throw 'Did not restore the previous folder with locked installer.'
    }
    & {
        # Dot-source only the fixture copy, in an isolated scope, to exercise
        # the real environment helper without invoking cargo, pnpm or NSIS.
        . $packager -TargetDir $target -SkipBuild -SkipInstaller
        $key = 'VODKA_FIXTURE_' + [guid]::NewGuid().ToString('N')
        try {
            Invoke-Build $fixture @{ $key = '1' } {
                if ([Environment]::GetEnvironmentVariable($key) -ne '1') { throw 'Variable not set.' }
                $LASTEXITCODE = 0
            }
            if ($null -ne [Environment]::GetEnvironmentVariable($key)) { throw 'Absent variable became empty.' }
            [Environment]::SetEnvironmentVariable($key, 'prior')
            try {
                Invoke-Build $fixture @{ $key = $null } {
                    if ($null -ne [Environment]::GetEnvironmentVariable($key)) { throw 'Variable not removed.' }
                    throw 'Simulated command failure.'
                }
                throw 'Ignored command failure.'
            } catch {
                if ($_.Exception.Message -ne 'Simulated command failure.') { throw }
            }
            if ([Environment]::GetEnvironmentVariable($key) -ne 'prior') { throw 'Variable not restored.' }
        } finally {
            Remove-Item -LiteralPath "Env:$key" -ErrorAction SilentlyContinue
        }
    }
    if (Test-Path -LiteralPath $setup) { throw 'Stale installer survived.' }
    $sums = [IO.File]::ReadAllText((Join-Path $fixture 'dist\SHA256SUMS.txt')).Trim()
    if ($sums -ne "$((Get-FileHash -LiteralPath $zip).Hash)  vodka-win64.zip") { throw 'Incorrect sums.' }
    $archive = [IO.Compression.ZipFile]::OpenRead($zip)
    try {
        $scripts = @($archive.Entries.FullName -like 'linux/*')
        if (Compare-Object $linux $scripts) { throw "Unexpected Linux files: $scripts" }
        $shaders = @($archive.Entries.FullName -like 'shader-replace/*')
        $expected = @('shader-replace/bbbbbbbbbbbbbbbb.compute.dxil', "shader-replace/$shadow.dxil", $odName) + $sidecars
        if (Compare-Object $expected $shaders) {
            throw "Unexpected packaged shaders: $shaders"
        }
        $reader = [IO.StreamReader]::new($archive.GetEntry($odName).Open())
        try {
            if ($reader.ReadToEnd() -ne ('2' * 32)) { throw 'Wrong Blackwell shader in ZIP.' }
        } finally { $reader.Dispose() }
    } finally { $archive.Dispose() }

    # An old archive on disk must not join a Windows-only mirror upload.
    $linuxName = 'vodka-linux-x86_64.tar.gz'
    $linuxArchive = Join-Path $fixture "dist\$linuxName"
    Set-FixtureFile "dist/$linuxName" 'old archive'
    $assets = @(& $mirror @mirrorArgs)
    if (Compare-Object @('vodka-win64.zip', 'SHA256SUMS.txt') $assets) { throw "Unexpected Windows assets: $assets" }

    foreach ($bad in @(
        @{},
        @{ LinuxLauncher = "$native.missing"; LinuxLauncherSha256 = $linuxBuild.LinuxLauncherSha256 },
        @{ LinuxLauncher = $native; LinuxLauncherSha256 = '0' * 64 },
        @{ LinuxLauncher = $native; LinuxLauncherSha256 = $linuxBuild.LinuxLauncherSha256; BuildId = 'aaaaaaaaaaaa-20260101000001' }
    )) {
        try {
            & $packager -TargetDir $target -SkipBuild -SkipInstaller -WithLinux @bad
            throw 'A broken launcher was packaged'
        } catch {
            if ($_.Exception.Message -notmatch 'Pass -LinuxLauncher|Missing Linux Tauri launcher|SHA-256 mismatch|BuildId differs') { throw }
        }
        if ([IO.File]::ReadAllText($linuxArchive) -ne 'old archive') { throw 'Failed build replaced the archive' }
    }
    & $packager -TargetDir $target -SkipBuild -SkipInstaller -WithLinux @linuxBuild
    $sums = @(Get-Content -LiteralPath (Join-Path $fixture 'dist\SHA256SUMS.txt'))
    $expectedSums = @(
        "$((Get-FileHash -LiteralPath $zip).Hash)  vodka-win64.zip"
        "$((Get-FileHash -LiteralPath $linuxArchive).Hash)  $linuxName"
    )
    if (Compare-Object $expectedSums $sums) { throw "Incorrect combined sums: $sums" }
    $assets = @(& $mirror @mirrorArgs)
    if (Compare-Object @('vodka-win64.zip', $linuxName, 'SHA256SUMS.txt') $assets) { throw "Unexpected combined assets: $assets" }
    $entries = @(python -B -c "import sys, tarfile; print(*tarfile.open(sys.argv[1]).getnames(), sep='\n')" $linuxArchive)
    if ($LASTEXITCODE -or 'vodka/vodka-launcher' -notin $entries -or
        @($entries -like '*launcher*').Count -ne 1 -or @($entries -like '*.py').Count -ne 0 -or
        (Compare-Object @($expected | ForEach-Object { "vodka/$_" }) @($entries -like 'vodka/shader-replace/*.*'))) {
        throw "Incorrect Linux archive: $entries"
    }
    [IO.File]::Delete($linuxArchive)
    Assert-MirrorFailure 'Missing .*vodka-linux-x86_64\.tar\.gz'
    # A valid ZIP digest elsewhere in SHA256SUMS.txt must not validate this archive.
    Copy-Item -LiteralPath $zip -Destination $linuxArchive
    Assert-MirrorFailure 'does not match vodka-linux-x86_64\.tar\.gz'

    $odPath = Join-Path $fixture "target/$odName"
    Remove-Item -LiteralPath $odPath
    Assert-PackageFailure 'Missing shader output .*nvidia-od'
    Set-FixtureFile "target/$odName" 'short'
    Assert-PackageFailure 'nvidia-od.*incomplete or stale'
    Set-FixtureFile "target/$odName" ('0' * 32)
    Assert-PackageFailure 'identical to the optimized shader'
    Set-FixtureFile "target/$odName" ('2' * 32)
    [IO.File]::SetLastWriteTimeUtc($odPath, [DateTime]::UtcNow.AddDays(-1))
    Assert-PackageFailure 'nvidia-od.*incomplete or stale'
    Set-FixtureFile "target/$odName" ('2' * 32)
    $extra = 'dist/vodka-win64/shader-replace/nvidia-od/bbbbbbbbbbbbbbbb.compute.dxil'
    Set-FixtureFile $extra 'user file'
    Assert-PackageFailure 'Move .*nvidia-od.*bbbbbbbbbbbbbbbb'
    Remove-Item -LiteralPath (Join-Path $fixture $extra)
    & $packager -TargetDir $target -SkipBuild -SkipInstaller
    if (Test-Path -LiteralPath $linuxArchive) { throw 'Stale Linux package survived.' }

    Set-FixtureFile $lock ("[[package]]`n$package" -replace '1\.2\.3', '1.2.4')
    Assert-PackageFailure 'Versions disagree: .*Cargo\.lock=1\.2\.4'
    Set-FixtureFile $lock ("[[package]]`n$package" -replace 'larp-launcher', 'other')
    Assert-PackageFailure 'Expected one larp-launcher package'
    Set-FixtureFile $lock "[[package]]`n$package"
    Set-FixtureFile 'launcher/package.json' '{}'
    Assert-PackageFailure 'Versions disagree'
    Set-FixtureFile 'launcher/package.json' '{"version":"1.2.3"}'
    foreach ($bad in 'missing', "$list];", ($list + '"aaaaaaaaaaaaaaaa.pixel", UNKNOWN];')) {
        Set-FixtureFile $rust $bad
        Assert-PackageFailure 'RETIRED'
    }
    Set-FixtureFile $rust ($list + '"aaaaaaaaaaaaaaaa.pixel"];')
    Set-FixtureFile 'launcher/src-tauri/icons/icon-8.png' 'unexpected'
    Assert-PackageFailure '\?\? launcher/src-tauri/icons/icon-8\.png'
    Remove-Item -LiteralPath (Join-Path $fixture 'launcher/src-tauri/icons/icon-8.png')
    Set-FixtureFile 'shaders/replace/local.hlsli' 'untracked'
    Assert-PackageFailure '\?\? shaders/replace/local\.hlsli'
    Set-FixtureFile 'target/shader-replace/bbbbbbbbbbbbbbbb.compute.dxil' ('1' * 32)
    Set-FixtureFile "target/shader-replace/$shadow.dxil" ('0' * 32)
    Set-FixtureFile "target/$odName" ('2' * 32)
    & $packager -TargetDir $target -SkipBuild -SkipInstaller -AllowDirty
    Write-Host 'Release packaging checks passed.'
} finally {
    if ((Test-Path -LiteralPath $fixture) -and (Resolve-Path -LiteralPath $fixture).ProviderPath -eq $fixture -and
        $fixture.StartsWith($temp, [StringComparison]::OrdinalIgnoreCase)) {
        Remove-Item -LiteralPath $fixture -Recurse -Force
    }
}
