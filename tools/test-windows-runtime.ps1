# Run native Windows fixtures under an inherited CPU/commit limit.
param(
    [Parameter(Mandatory=$true)][string]$Fixtures,
    [int]$MemoryGiB = 4,
    [switch]$Cli,
    [string]$CliOutput
)
$ErrorActionPreference = 'Stop'
if ($MemoryGiB -lt 1) { throw 'MemoryGiB must be positive' }
$env:CARGO_BUILD_JOBS = '4'
$env:RAYON_NUM_THREADS = '4'
$env:OMP_NUM_THREADS = '4'
Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;
public static class RuntimeJob {
    [StructLayout(LayoutKind.Sequential)]
    struct BasicLimits {
        public long ProcessTime, JobTime;
        public uint Flags;
        public UIntPtr MinWorkingSet, MaxWorkingSet;
        public uint ActiveProcesses;
        public UIntPtr Affinity;
        public uint Priority, Scheduling;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct IoCounters {
        public ulong ReadOperations, WriteOperations, OtherOperations;
        public ulong ReadBytes, WriteBytes, OtherBytes;
    }
    [StructLayout(LayoutKind.Sequential)]
    struct ExtendedLimits {
        public BasicLimits Basic;
        public IoCounters Io;
        public UIntPtr ProcessMemory, JobMemory, PeakProcessMemory, PeakJobMemory;
    }
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr CreateJobObject(IntPtr attributes, string name);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool SetInformationJobObject(IntPtr job, int kind, ref ExtendedLimits info, uint size);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool AssignProcessToJobObject(IntPtr job, IntPtr process);
    [DllImport("kernel32.dll", SetLastError=true)]
    static extern bool QueryInformationJobObject(IntPtr job, int kind, out ExtendedLimits info, uint size, IntPtr returned);
    static IntPtr handle;
    public static void Start(ulong bytes) {
        handle = CreateJobObject(IntPtr.Zero, null);
        if (handle == IntPtr.Zero) throw new Win32Exception();
        var limits = new ExtendedLimits();
        // JOB_OBJECT_LIMIT_JOB_MEMORY | KILL_ON_JOB_CLOSE; descendants inherit this job.
        limits.Basic.Flags = 0x2200;
        limits.JobMemory = new UIntPtr(bytes);
        if (!SetInformationJobObject(handle, 9, ref limits, (uint)Marshal.SizeOf(limits))) throw new Win32Exception();
        if (!AssignProcessToJobObject(handle, Process.GetCurrentProcess().Handle)) throw new Win32Exception();
    }
    public static ulong PeakCommit() {
        ExtendedLimits limits;
        if (!QueryInformationJobObject(handle, 9, out limits, (uint)Marshal.SizeOf(typeof(ExtendedLimits)), IntPtr.Zero)) throw new Win32Exception();
        return limits.PeakJobMemory.ToUInt64();
    }
}
'@
[RuntimeJob]::Start([uint64]$MemoryGiB * 1GB)
$process = [System.Diagnostics.Process]::GetCurrentProcess()
$process.PriorityClass = 'Idle'
$process.ProcessorAffinity = [IntPtr]15
Set-Location (Join-Path $PSScriptRoot '..')
Write-Output ('Native Windows: ' + (& rustc +stable -V))
try {
    if ($Cli) {
        if (!$CliOutput) { throw '-Cli requires a fresh -CliOutput directory' }
        & cargo +stable clippy --locked --manifest-path rust/Cargo.toml -p jpegxs-cli --all-targets -- -D warnings
        if ($LASTEXITCODE -ne 0) { throw 'CLI Clippy failed' }
        & cargo +stable test --locked --manifest-path rust/Cargo.toml -p jpegxs-cli --all-targets
        if ($LASTEXITCODE -ne 0) { throw 'CLI tests failed' }
        & cargo +stable build --locked --manifest-path rust/Cargo.toml -p jpegxs-cli
        if ($LASTEXITCODE -ne 0) { throw 'CLI build failed' }
        & python tools/test-cli.py rust/target/debug/jpegxs-enc.exe rust/target/debug/jpegxs-dec.exe $Fixtures $CliOutput
        if ($LASTEXITCODE -ne 0) { throw 'Native CLI C-fixture replay failed' }
    } else {
    foreach ($workers in @(1, 4)) {
        & cargo +stable run --locked --manifest-path tools/wasm-gate/Cargo.toml -- $Fixtures $workers
        if ($LASTEXITCODE -ne 0) { throw "Runtime fixtures failed, workers=$workers, exit=$LASTEXITCODE" }
    }
    & cargo +stable check --locked --manifest-path rust/Cargo.toml -p jpeg-xs --lib --no-default-features
    if ($LASTEXITCODE -ne 0) { throw 'no_std library check failed' }
    }
} finally {
    Write-Output ('Windows job: commit-cap=' + $MemoryGiB + 'GiB; peak-job-commit-bytes=' + [RuntimeJob]::PeakCommit())
}
