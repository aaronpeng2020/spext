//! 本机物理内存。

/// 物理内存（字节）；拿不到时返回 `None`。
pub fn total_memory_bytes() -> Option<u64> {
    imp::total_memory_bytes()
}

#[cfg(target_os = "macos")]
mod imp {
    pub fn total_memory_bytes() -> Option<u64> {
        let mut value: u64 = 0;
        let mut len = std::mem::size_of::<u64>();
        let name = c"hw.memsize";
        // SAFETY: 传入的缓冲区是一个 u64，长度如实给出；sysctlbyname 只写这么多字节。
        let rc = unsafe {
            libc::sysctlbyname(
                name.as_ptr(),
                (&mut value as *mut u64).cast(),
                &mut len,
                std::ptr::null_mut(),
                0,
            )
        };
        (rc == 0 && value > 0).then_some(value)
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod imp {
    pub fn total_memory_bytes() -> Option<u64> {
        // SAFETY: sysconf 只读系统参数。
        let (pages, page) = unsafe {
            (
                libc::sysconf(libc::_SC_PHYS_PAGES),
                libc::sysconf(libc::_SC_PAGESIZE),
            )
        };
        (pages > 0 && page > 0).then(|| pages as u64 * page as u64)
    }
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    pub fn total_memory_bytes() -> Option<u64> {
        // SAFETY: MEMORYSTATUSEX 是普通的 C 结构体，按文档先填 dwLength。
        unsafe {
            let mut status: MEMORYSTATUSEX = std::mem::zeroed();
            status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            (GlobalMemoryStatusEx(&mut status) != 0 && status.ullTotalPhys > 0)
                .then_some(status.ullTotalPhys)
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn reports_some_memory() {
        let bytes = super::total_memory_bytes().expect("total memory");
        // CI 的机器至少有 4 GB
        assert!(bytes >= 4 << 30, "{bytes}");
    }
}
