[CmdletBinding(DefaultParameterSetName = 'Recorded')]
param(
    [ValidateSet('Debug', 'Release')]
    [string]$Configuration = 'Release',
    [Parameter(ParameterSetName = 'Explicit')][string]$Version,
    [Parameter(ParameterSetName = 'Patch')][switch]$NextPatch
)

$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
$record = Join-Path $project 'VERSION'
$target = Join-Path $project 'target'
$buildTemp = [IO.Directory]::CreateDirectory((Join-Path $target 'build-temp')).FullName

function Read-BuildVersion([string]$Value) {
    if ($Value -cnotmatch '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$') {
        throw "Expected a version such as 0.1.0, got '$Value'."
    }
    $parsed = [version]$Value
    if (@($parsed.Major, $parsed.Minor, $parsed.Build) -gt 65535) {
        throw 'Windows file version components must fit in 16 bits.'
    }
    return $parsed
}

# Serialize builds that may update the shared version.
$lockPath = Join-Path $target 'rustyfin-build.lock'
while ($true) {
    try {
        $lock = [IO.File]::Open($lockPath, 'OpenOrCreate', 'ReadWrite', 'None')
        break
    } catch [IO.IOException] {
        if (($_.Exception.GetBaseException().HResult -band 0xffff) -notin 32, 33) { throw }
        Start-Sleep -Milliseconds 200
    }
}

$previousVersion = $env:RUSTYFIN_BUILD_VERSION
$previousTemp = $env:TEMP
$previousTmp = $env:TMP
$staged = $null
Push-Location -LiteralPath $project
try {
    $last = if ([IO.File]::Exists($record)) { Read-BuildVersion ([IO.File]::ReadAllText($record).Trim()) }
    $next = if ($PSBoundParameters.ContainsKey('Version')) {
        Read-BuildVersion $Version
    } elseif ($null -eq $last) {
        [version]'0.1.0'
    } elseif ($NextPatch) {
        Read-BuildVersion ('{0}.{1}.{2}' -f $last.Major, $last.Minor, ($last.Build + 1))
    } else {
        $last
    }
    if ($PSBoundParameters.ContainsKey('Version') -and $null -ne $last -and $next -le $last) {
        throw "The requested version $next must be newer than $last."
    }

    $env:RUSTYFIN_BUILD_VERSION = $next.ToString()
    $env:TEMP = $buildTemp
    $env:TMP = $buildTemp
    $cargoArgs = @('build', '--locked', '--bin', 'rustyfin', '--target-dir', $target, '--message-format=json-render-diagnostics')
    if ($Configuration -eq 'Release') { $cargoArgs += '--release' }
    Write-Host "Building RustyFin $next ($Configuration)"
    $exe = $null
    & cargo @cargoArgs | ForEach-Object {
        $message = ConvertFrom-Json -InputObject $_
        if ($message.reason -eq 'compiler-artifact' -and $message.target.name -eq 'rustyfin' -and $message.executable) {
            $exe = $message.executable
        }
    }
    if ($LASTEXITCODE -ne 0) { throw "Cargo failed. Version $next was not recorded." }
    if (!$exe -or [Diagnostics.FileVersionInfo]::GetVersionInfo($exe).ProductVersion -ne $next.ToString()) {
        throw "The built executable did not report RustyFin $next."
    }

    if ($next -ne $last) {
        $staged = Join-Path $project ([IO.Path]::GetRandomFileName())
        [IO.File]::WriteAllText($staged, $next.ToString() + [Environment]::NewLine, [Text.UTF8Encoding]::new($false))
        if ($null -eq $last) {
            [IO.File]::Move($staged, $record)
        } else {
            [IO.File]::Replace($staged, $record, [System.Management.Automation.Language.NullString]::Value)
        }
    }
    Write-Host "Built RustyFin $next at $exe"
} finally {
    if ($staged -and [IO.File]::Exists($staged)) { [IO.File]::Delete($staged) }
    $env:RUSTYFIN_BUILD_VERSION = $previousVersion
    $env:TEMP = $previousTemp
    $env:TMP = $previousTmp
    Pop-Location
    $lock.Dispose()
}
