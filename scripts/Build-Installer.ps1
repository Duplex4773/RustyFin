[CmdletBinding()]
param(
    [string]$IsccPath,
    [switch]$RequireSystemCrt,
    [switch]$RemapInnoLoader,
    [string]$WindowsInputs
)

$ErrorActionPreference = 'Stop'
$project = Split-Path -Parent $PSScriptRoot
if (!$IsccPath) {
    $IsccPath = @(
        (Get-Command ISCC.exe -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1 -ExpandProperty Source)
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe"
        "$env:ProgramFiles\Inno Setup 6\ISCC.exe"
        "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe"
    ) | Where-Object { $_ -and (Test-Path -LiteralPath $_ -PathType Leaf) } | Select-Object -First 1
}
if (!$IsccPath) { throw 'Install Inno Setup 6.3 or newer, or supply -IsccPath.' }

$definitions = @()
if ($WindowsInputs) {
    $minimum = & python -B (Join-Path $PSScriptRoot 'windows_retail.py') --inputs $WindowsInputs --iscc $IsccPath
    if ($LASTEXITCODE -ne 0) { throw 'Windows retail input validation failed.' }
    $definitions = @("/DSystemCrtMinimum=$minimum", '/DRetailInputs=1')
    $RemapInnoLoader = $true
} else {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
    $vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if (!$vs) { throw 'Install the Visual Studio x64 C++ build tools and redistributable files.' }
    $crtVersion = (Get-Content -LiteralPath "$vs\VC\Auxiliary\Build\Microsoft.VCRedistVersion.default.txt" -Raw).Trim()
    $crtDirs = @(Get-ChildItem -Path "$vs\VC\Redist\MSVC\$crtVersion\x64\Microsoft.VC*.CRT" -Directory)
    if ($crtDirs.Count -ne 1) { throw "Cannot locate the x64 Visual C++ $crtVersion redistributable." }

    $definitions = @("/DCrtDir=$($crtDirs[0].FullName)")
    if ($RequireSystemCrt) {
        $runtimeNames = @('vcruntime140.dll', 'vcruntime140_1.dll', 'msvcp140.dll')
        $runtimeVersions = @(foreach ($name in $runtimeNames) {
            $file = Get-Item -LiteralPath (Join-Path $crtDirs[0].FullName $name)
            $info = $file.VersionInfo
            [version]::new($info.FileMajorPart, $info.FileMinorPart, $info.FileBuildPart, $info.FilePrivatePart)
        })
        $minimum = $runtimeVersions | Sort-Object -Descending | Select-Object -First 1
        $definitions = @("/DSystemCrtMinimum=$minimum")
    }
}

$release = Join-Path $project 'target\release'
$exe = Get-Item -LiteralPath (Join-Path $release 'rustyfin.exe')
$version = $exe.VersionInfo.ProductVersion
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'Build the numbered release executable with scripts\Build.ps1 first.' }
if ($WindowsInputs -and $version -ne (Get-Content -LiteralPath (Join-Path $project 'VERSION') -Raw).Trim()) {
    throw 'The Windows retail executable does not match the checkout version.'
}
$name = "RustyFin-$version-windows-x64-setup.exe"
$output = [IO.Directory]::CreateDirectory((Join-Path $project 'target\installer')).FullName
$work = [IO.Directory]::CreateDirectory((Join-Path $project ("target\build-temp\installer-" + [guid]::NewGuid()))).FullName
$staged = Join-Path $work $name
$final = Join-Path $output $name
$previousTemp = $env:TEMP
$previousTmp = $env:TMP
try {
    $env:TEMP = $work
    $env:TMP = $work
    & $IsccPath /Qp @definitions "/O$work" (Join-Path $project 'installer\RustyFin.iss')
    if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed with exit code $LASTEXITCODE." }
    if ([Diagnostics.FileVersionInfo]::GetVersionInfo($staged).ProductVersion.Trim() -ne $version) {
        throw "The installer version does not match RustyFin $version."
    }
    if ($RemapInnoLoader) {
        & python -B (Join-Path $PSScriptRoot 'remap_inno_loader.py') $staged
        if ($LASTEXITCODE -ne 0) { throw 'Could not remap the Inno loader.' }
    }
    if ([IO.File]::Exists($final)) {
        [IO.File]::Replace($staged, $final, [System.Management.Automation.Language.NullString]::Value)
    } else {
        [IO.File]::Move($staged, $final)
    }
    Get-Item -LiteralPath $final
} finally {
    $env:TEMP = $previousTemp
    $env:TMP = $previousTmp
    if ([IO.File]::Exists($staged)) { [IO.File]::Delete($staged) }
    if (@(Get-ChildItem -LiteralPath $work -Force).Count -eq 0) { [IO.Directory]::Delete($work) }
}
