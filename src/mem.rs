//! This process's memory use, for the log.

use windows_sys::Win32::System::{
    ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS},
    Threading::GetCurrentProcess,
};

/// (private MB, working set MB, peak working set MB)
pub fn usage() -> (f64, f64, f64) {
    // SAFETY: a plain C struct filled in by the call, for the current process's pseudo-handle.
    unsafe {
        let mut c: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size_of::<PROCESS_MEMORY_COUNTERS>() as u32);
        let mb = |b: usize| b as f64 / (1 << 20) as f64;
        (mb(c.PagefileUsage), mb(c.WorkingSetSize), mb(c.PeakWorkingSetSize))
    }
}

pub fn text() -> String {
    let (private, ws, peak) = usage();
    format!("private={private:.1}MB working_set={ws:.1}MB peak={peak:.1}MB")
}

/// Give freed heap memory back to Windows.
pub fn trim() {
    use windows_sys::Win32::System::{
        Memory::{GetProcessHeap, HeapOptimizeResources, HeapSetInformation},
        SystemServices::HEAP_OPTIMIZE_RESOURCES_INFORMATION,
    };
    let info = HEAP_OPTIMIZE_RESOURCES_INFORMATION { Version: 1, Flags: 0 };
    // SAFETY: only drops the heap's caches of free memory; the struct is the one this request takes.
    unsafe { HeapSetInformation(GetProcessHeap(), HeapOptimizeResources, (&raw const info).cast(), size_of_val(&info)) };
}
