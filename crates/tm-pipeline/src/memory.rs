//! Process peak resident memory, per platform. Returns 0 when unknown.

#[cfg(windows)]
#[allow(unsafe_code)]
pub fn peak_rss_bytes() -> u64 {
    use windows_sys::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: plain FFI call with a correctly sized, zeroed out-struct.
    unsafe {
        let mut c: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) != 0 {
            c.PeakWorkingSetSize as u64
        } else {
            0
        }
    }
}

#[cfg(unix)]
#[allow(unsafe_code)]
pub fn peak_rss_bytes() -> u64 {
    // SAFETY: getrusage fills a zeroed struct we own.
    let maxrss = unsafe {
        let mut u: libc::rusage = std::mem::zeroed();
        if libc::getrusage(libc::RUSAGE_SELF, &mut u) != 0 {
            return 0;
        }
        u.ru_maxrss as u64
    };
    // Linux reports kilobytes, macOS bytes.
    if cfg!(target_os = "macos") {
        maxrss
    } else {
        maxrss * 1024
    }
}

#[cfg(not(any(windows, unix)))]
pub fn peak_rss_bytes() -> u64 {
    0
}

#[cfg(test)]
mod tests {
    #[test]
    fn reports_something() {
        let v = vec![1u8; 8 << 20];
        assert!(super::peak_rss_bytes() >= v.len() as u64 / 2);
    }
}
