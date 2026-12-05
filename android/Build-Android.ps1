param(
    [string]$Ndk = $env:ANDROID_NDK_HOME,
    [ValidateSet('arm64-v8a','x86_64')][string[]]$Abi = @('arm64-v8a','x86_64'),
    [switch]$NativeHdrPrototype,
    [switch]$Release,
    [ValidatePattern('^[1-9][0-9]*\z')][string]$Hotfix
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$releaseRustFlags = $env:CARGO_ENCODED_RUSTFLAGS
$releaseRustStrip = $env:CARGO_PROFILE_RELEASE_STRIP
$profile = 'debug'
$cargoProfile = @()
$assembleTask = ':app:assembleDebug'
$stripBridge = '--strip-debug'
if ($Release) {
    if ($NativeHdrPrototype -or !$releaseRustFlags) {
        throw 'Use scripts/release.py to build a public APK with Rust path remapping.'
    }
    $profile = 'release'
    $cargoProfile = @('--release')
    $assembleTask = ':app:assembleRelease'
    $stripBridge = '--strip-all'
}
$sdk = $env:ANDROID_HOME
if (!$sdk) {
    $sdk = Join-Path $env:LOCALAPPDATA 'Android\Sdk'
    $env:ANDROID_HOME = $sdk
}
if (!$Ndk) {
    $Ndk = Join-Path $sdk 'ndk\27.2.12479018'
}
$llvm = Join-Path $Ndk 'toolchains\llvm\prebuilt\windows-x86_64\bin'
if (!(Test-Path (Join-Path $llvm 'llvm-ar.exe'))) {
    throw 'Install NDK r27c or pass its directory using -Ndk.'
}
if (!$env:JAVA_HOME) {
    throw 'Set JAVA_HOME to a JDK 21 installation.'
}

$root = Split-Path $PSScriptRoot
$manifest = Join-Path $root 'crates\android-bridge\Cargo.toml'
$build = Join-Path $PSScriptRoot 'app\build'
$generated = Join-Path $build 'generated'
$brand = Join-Path $generated 'brand'
New-Item -ItemType Directory -Force $brand | Out-Null
Copy-Item -LiteralPath (Join-Path $root 'assets\brand\waterline.png') -Destination $brand
$env:CARGO_TARGET_DIR = Join-Path $PSScriptRoot '.gradle\rust-target'
$cache = Join-Path $env:LOCALAPPDATA 'RustyFinAndroidTools'
$gradleOptions = @()
if ($PSBoundParameters.ContainsKey('Hotfix')) {
    $gradleOptions += "-PrustyfinHotfix=$Hotfix"
}
if ($Release) {
    $jnaAar = Join-Path $cache 'jna-5.17.0-rustyfin-release.aar'
    $jnaHash = '924490970ABE18BE543291CF0BC3F7FC7D5941C3967BACFC78DC3F6C25548100'
    if (!(Test-Path -LiteralPath $jnaAar) -or (Get-FileHash -LiteralPath $jnaAar).Hash -ne $jnaHash) {
        throw 'Install the verified JNA release AAR in the RustyFin Android tools cache. See android/README.md.'
    }
    $gradleOptions += "-PrustyfinReleaseJnaAar=$jnaAar"
}
$mpvRelease = '2026-09-17'
$mpv = "mpv-android-$mpvRelease.apk"
$hash = 'C3B505E45B919B767B9867E7F0D16FD823D77BC7C9A6E6B181B80EA60C018A70'
$url = "https://github.com/mpv-android/mpv-android/releases/download/$mpvRelease/app-default-universal-release.apk"
$hdrMpv = 'mpvrx-fongmi-v3.2.0.apk'
$hdrHash = '8026C7337ECD1D4760D133ED82B7573EFFB6B3A15A67B231413C1AC7CC19D3BD'
$hdrUrl = 'https://github.com/Riteshp2001/mpvRx/releases/download/v3.2.0/mpvRx-fongmi-v3.2.0.apk'
$libraries = @('mpv','avcodec','avdevice','avfilter','avformat','avutil','c++_shared','swresample','swscale')
$jniDirectory = 'jniLibs'
if ($NativeHdrPrototype) {
    $mpv = $hdrMpv
    $hash = $hdrHash
    $url = $hdrUrl
    $libraries = @('mpv','ffmpeg','c++_shared')
    $jniDirectory = 'hdrJniLibs'
}
New-Item -ItemType Directory -Force $cache,$generated | Out-Null
function Open-VerifiedMpvArchive($Name, $Url, $Hash) {
    $file = Join-Path $cache $Name
    if (!(Test-Path -LiteralPath $file)) {
        $temporary = Join-Path $generated "$Name.download"
        curl.exe --fail --silent --show-error --location --retry 2 $Url --output $temporary
        if ((Get-FileHash -LiteralPath $temporary).Hash -ne $Hash) { throw "Unexpected checksum for $Name." }
        Move-Item -LiteralPath $temporary -Destination $file
    }
    if ((Get-FileHash -LiteralPath $file).Hash -ne $Hash) { throw "Unexpected checksum for $Name." }
    return [System.IO.Compression.ZipFile]::OpenRead($file)
}

$targets = @{ 'arm64-v8a' = 'aarch64-linux-android'; 'x86_64' = 'x86_64-linux-android' }
$firstLibrary = $null
$archive = Open-VerifiedMpvArchive $mpv $url $hash
$hdrArchive = $null
try {
    if (!$NativeHdrPrototype) {
        $hdrArchive = Open-VerifiedMpvArchive $hdrMpv $hdrUrl $hdrHash
    }
    if ($Release) {
        $env:CARGO_ENCODED_RUSTFLAGS = $releaseRustFlags + [char]31 + '-Clink-arg=-Wl,-z,max-page-size=16384'
        # UniFFI discovers binding metadata in the original library's symbol table.
        $env:CARGO_PROFILE_RELEASE_STRIP = 'none'
    }
    foreach ($name in $Abi) {
        $target = $targets[$name]
        $linker = Join-Path $llvm "$($target)26-clang.cmd"
        $varTarget = $target.Replace('-', '_')
        [Environment]::SetEnvironmentVariable("CARGO_TARGET_$($varTarget.ToUpperInvariant())_LINKER", $linker)
        [Environment]::SetEnvironmentVariable("CARGO_TARGET_$($varTarget.ToUpperInvariant())_RUSTFLAGS", '-C link-arg=-Wl,-z,max-page-size=16384')
        [Environment]::SetEnvironmentVariable("CC_$varTarget", $linker)
        [Environment]::SetEnvironmentVariable("AR_$varTarget", (Join-Path $llvm 'llvm-ar.exe'))
        cargo build --locked --manifest-path $manifest --lib --target $target @cargoProfile
        $library = Join-Path $env:CARGO_TARGET_DIR "$target\$profile\librustyfin_android.so"
        if (!$firstLibrary) { $firstLibrary = $library }

        $destination = Join-Path $generated "$jniDirectory\$name"
        New-Item -ItemType Directory -Force $destination | Out-Null
        foreach ($libraryName in $libraries) {
            $entry = $archive.GetEntry("lib/$name/lib$libraryName.so")
            if (!$entry) { throw "Missing $libraryName for $name." }
            [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, (Join-Path $destination $entry.Name), $true)
        }
        if ($hdrArchive) {
            $hdrDestination = Join-Path $generated "nativeHdrJniLibs\$name"
            New-Item -ItemType Directory -Force $hdrDestination | Out-Null
            $hdrLibrary = Join-Path $hdrDestination 'libhdr.so'
            foreach ($libraryName in @('mpv','ffmpeg')) {
                $entry = $hdrArchive.GetEntry("lib/$name/lib$libraryName.so")
                if (!$entry) { throw "Missing HDR $libraryName for $name." }
                $targetPath = if ($libraryName -eq 'mpv') { $hdrLibrary } else { Join-Path $hdrDestination $entry.Name }
                [System.IO.Compression.ZipFileExtensions]::ExtractToFile($entry, $targetPath, $true)
                if ($Release) {
                    & (Join-Path $llvm 'llvm-strip.exe') --strip-all $targetPath
                }
            }
            # Released with separate FFmpeg modules and the same libc++ dependency as stock mpv.
            python -B (Join-Path $PSScriptRoot 'rename-hdr-soname.py') $hdrLibrary
        }
        $packagedLibrary = Join-Path $destination 'librustyfin_android.so'
        & (Join-Path $llvm 'llvm-strip.exe') $stripBridge -o $packagedLibrary $library
    }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $releaseRustFlags
    $env:CARGO_PROFILE_RELEASE_STRIP = $releaseRustStrip
    $archive.Dispose()
    if ($hdrArchive) { $hdrArchive.Dispose() }
}

Push-Location (Split-Path $manifest)
try {
    cargo run --locked --features bindings --bin bindings -- generate --library $firstLibrary --language kotlin --config uniffi.toml --out-dir (Join-Path $generated 'bindings') --no-format
} finally {
    Pop-Location
}
$hdr = $NativeHdrPrototype.ToString().ToLowerInvariant()
& (Join-Path $PSScriptRoot 'gradlew.bat') -p $PSScriptRoot $assembleTask "-PrustyfinAbis=$($Abi -join ',')" "-PrustyfinNativeHdr=$hdr" @gradleOptions
if ($NativeHdrPrototype) {
    $prototype = Join-Path $build 'outputs\prototype'
    New-Item -ItemType Directory -Force $prototype | Out-Null
    Copy-Item -LiteralPath (Join-Path $build 'native-hdr\outputs\apk\debug\app-debug.apk') -Destination (Join-Path $prototype 'rustyfin-native-hdr-debug.apk')
}
