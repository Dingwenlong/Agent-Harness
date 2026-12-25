# Run from the workspace root when the test child cannot create junctions.
# Rust creates, owns and removes the fixture. Never take a user-supplied path.
param([switch]$Workspace)
$ErrorActionPreference = 'Stop'
$previous = $env:CENTAURUS_TEST_JUNCTION_PARENT
try {
    $env:CENTAURUS_TEST_JUNCTION_PARENT = '1'
    $prepared = $false
    $suite = if ($Workspace) {
        '--release','--workspace','--no-fail-fast','--','--nocapture','--test-threads=2'
    } else {
        '-p','agent-daemon','--bin','agent-daemon','--features','runtime-isolation',
        'runtime::tests::root_entry_retarget_stops_admission_without_unlocking_original',
        '--','--exact','--nocapture','--test-threads=1'
    }
    cargo test --offline --locked @suite | ForEach-Object {
        if ($_ -cmatch '^junction-fixture (r11-[0-9a-f]{32})$') {
            if ($prepared) { throw 'Duplicate fixture request' }
            $root = Join-Path ([IO.Path]::GetTempPath()) $Matches[1]
            foreach ($path in $root, (Join-Path $root one), (Join-Path $root two)) {
                $info = Get-Item -LiteralPath $path -Force
                if (!$info.PSIsContainer -or ($info.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
                    throw 'Unexpected test directory'
                }
            }
            $links = [ordered]@{ first = 'one'; second = 'two'; third = 'one' }
            foreach ($link in $links.GetEnumerator()) {
                $path = Join-Path $root $link.Key
                $target = Join-Path $root $link.Value
                New-Item -Path $path -ItemType Junction -Target $target | Out-Null
                if ((Get-Item -LiteralPath $path).LinkType -ne 'Junction') { throw 'Expected a junction' }
            }
            New-Item -Path (Join-Path $root ready) -ItemType File | Out-Null
            $prepared = $true
        } else {
            $_
        }
    }
    if (!$prepared) { throw 'Missing Junction test fixture' }
    if ($LASTEXITCODE -ne 0) { throw 'Rust tests failed' }
} finally {
    $env:CENTAURUS_TEST_JUNCTION_PARENT = $previous
}
