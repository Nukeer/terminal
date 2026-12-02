//! Per-OS process measurements (resident memory, CPU time) and raw console input for the
//! echo child.
use std::time::Duration;

/// Resident set size of this process, in bytes. On macOS this is the peak (getrusage), which
/// over-reports an idle measurement — stated in the report notes.
pub fn rss_bytes() -> u64 {
    imp::rss_bytes()
}

/// User + kernel CPU time consumed by this process so far.
pub fn cpu_time() -> Duration {
    imp::cpu_time()
}

/// Switch stdin to raw mode: no line buffering, no echo by the console or tty itself.
pub fn raw_stdin() {
    imp::raw_stdin()
}

#[cfg(windows)]
mod imp {
    use std::time::Duration;
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Console::{
        ENABLE_ECHO_INPUT, ENABLE_LINE_INPUT, ENABLE_PROCESSED_INPUT, GetConsoleMode, GetStdHandle,
        STD_INPUT_HANDLE, SetConsoleMode,
    };
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};

    pub fn rss_bytes() -> u64 {
        // SAFETY: plain out-parameter call on the current-process pseudo handle.
        unsafe {
            let mut c: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
            c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
            if GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) == 0 {
                return 0;
            }
            c.WorkingSetSize as u64
        }
    }

    pub fn cpu_time() -> Duration {
        let ft = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
        // SAFETY: plain out-parameter call on the current-process pseudo handle.
        unsafe {
            let z = FILETIME {
                dwLowDateTime: 0,
                dwHighDateTime: 0,
            };
            let (mut c, mut e, mut k, mut u) = (z, z, z, z);
            if GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) == 0 {
                return Duration::ZERO;
            }
            // FILETIME counts 100 ns units.
            Duration::from_nanos((ft(k) + ft(u)) * 100)
        }
    }

    pub fn raw_stdin() {
        // SAFETY: console mode calls on this process's own stdin handle.
        unsafe {
            let h = GetStdHandle(STD_INPUT_HANDLE);
            let mut mode = 0;
            if GetConsoleMode(h, &mut mode) != 0 {
                mode &= !(ENABLE_LINE_INPUT | ENABLE_ECHO_INPUT | ENABLE_PROCESSED_INPUT);
                SetConsoleMode(h, mode);
            }
        }
    }
}

#[cfg(unix)]
mod imp {
    use std::time::Duration;

    fn rusage() -> libc::rusage {
        // SAFETY: getrusage fills the zeroed struct.
        unsafe {
            let mut r: libc::rusage = std::mem::zeroed();
            libc::getrusage(libc::RUSAGE_SELF, &mut r);
            r
        }
    }

    pub fn rss_bytes() -> u64 {
        #[cfg(target_os = "linux")]
        {
            // statm: size resident shared ... (in pages)
            if let Ok(s) = std::fs::read_to_string("/proc/self/statm")
                && let Some(pages) = s
                    .split_whitespace()
                    .nth(1)
                    .and_then(|v| v.parse::<u64>().ok())
            {
                // SAFETY: sysconf has no preconditions.
                let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as u64;
                return pages * page;
            }
            0
        }
        #[cfg(not(target_os = "linux"))]
        {
            // macOS reports ru_maxrss in bytes.
            rusage().ru_maxrss as u64
        }
    }

    pub fn cpu_time() -> Duration {
        let r = rusage();
        let tv = |t: libc::timeval| Duration::new(t.tv_sec as u64, t.tv_usec as u32 * 1000);
        tv(r.ru_utime) + tv(r.ru_stime)
    }

    pub fn raw_stdin() {
        // SAFETY: termios calls on fd 0 with a struct tcgetattr filled.
        unsafe {
            let mut t: libc::termios = std::mem::zeroed();
            if libc::tcgetattr(0, &mut t) == 0 {
                libc::cfmakeraw(&mut t);
                libc::tcsetattr(0, libc::TCSANOW, &t);
            }
        }
    }
}
