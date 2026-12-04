# Run each method and catalogue size in a fresh process to isolate memory high-water marks.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$BenchmarkBinary,
    [string[]]$Methods = @('newest', 'personalised', 'blend', 'cold-blend', 'explained-blend', 'local-seeds'),
    [int[]]$Sizes = @(100, 1000, 5000, 10000, 50000)
)
$ErrorActionPreference = 'Stop'
$binary = (Resolve-Path -LiteralPath $BenchmarkBinary).Path
"method,titles,repeats,build_p50_ms,row_p50_ms,row_p95_ms,refresh_p50_ms,refresh_p95_ms,order_digest,cpu_ms_per_refresh,peak_working_set_mib"
foreach ($size in $Sizes) {
    $rounds = switch ($size) {
        { $_ -le 100 } { 1001; break }
        { $_ -le 1000 } { 301; break }
        { $_ -le 5000 } { 101; break }
        { $_ -le 10000 } { 61; break }
        default { 31 }
    }
    foreach ($method in $Methods) {
        $info = [System.Diagnostics.ProcessStartInfo]::new()
        $info.FileName = $binary
        foreach ($value in @('scale', $method, $size, $rounds, '--sample-process')) {
            $info.ArgumentList.Add([string]$value)
        }
        $info.UseShellExecute = $false
        $info.CreateNoWindow = $true
        $info.RedirectStandardInput = $true
        $info.RedirectStandardOutput = $true
        $child = [System.Diagnostics.Process]::Start($info)
        try {
            if ($child.StandardOutput.ReadLine() -ne 'ready') { throw 'Warm-up failed' }
            $cpuStart = $child.TotalProcessorTime
            $child.StandardInput.WriteLine('start')
            $result = $child.StandardOutput.ReadLine()
            if (-not $result) { throw 'No benchmark result' }
            $child.Refresh()
            $cpu = ($child.TotalProcessorTime - $cpuStart).TotalMilliseconds / $rounds
            $rss = $child.PeakWorkingSet64 / 1MB
            $child.StandardInput.WriteLine('stop')
            $child.WaitForExit()
            if ($child.ExitCode -ne 0) { throw "Benchmark failed ($($child.ExitCode))" }
            [string]::Format([Globalization.CultureInfo]::InvariantCulture, '{0},{1:F4},{2:F2}', $result, $cpu, $rss)
        } finally {
            $child.StandardInput.Close()
            $child.Dispose()
        }
    }
}
