//! Giving large blocks of memory back to the system.

/// Blocks of at least this many bytes go back to the system as soon as they are freed. A page of
/// text or a thumbnail stays under it, a photo or a large file goes over it.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
const LARGE: std::ffi::c_int = 256 * 1024;

/// Makes the allocator of Linux (glibc) give large blocks back when they are freed. Call it first
/// thing in `main`, in an app that reads files of many megabytes.
///
/// glibc asks the system for each large block and gives it back, but only until the first one is
/// freed: it then raises the size of what counts as large, up to 32 MB, and keeps everything under
/// it for later. An image viewer that had closed its photos kept 340 MB (Ollada #15). Setting the
/// size turns that off. Other systems and other allocators do nothing here.
#[cfg_attr(all(target_os = "linux", target_env = "gnu"), allow(unsafe_code))]
pub fn give_back_large_blocks() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        // SAFETY: `mallopt` takes two integers and only changes a setting of the allocator.
        let accepted = unsafe { libc::mallopt(libc::M_MMAP_THRESHOLD, LARGE) };
        if accepted == 0 {
            log::warn!("the allocator does not take a size for the large blocks");
        }
    }
}

#[cfg(all(test, target_os = "linux", target_env = "gnu"))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::give_back_large_blocks;

    /// The memory of the process that is not of a file, in bytes.
    fn anonymous() -> usize {
        let status = std::fs::read_to_string("/proc/self/status").unwrap();
        let line = status.lines().find(|line| line.starts_with("RssAnon:"));
        let kilobytes = line.and_then(|line| line.split_whitespace().nth(1));
        kilobytes.unwrap().parse::<usize>().unwrap() * 1024
    }

    #[test]
    fn a_freed_block_goes_back() {
        const BLOCK: usize = 16 * 1024 * 1024;
        give_back_large_blocks();
        // The first one freed is what makes glibc keep the next ones.
        drop(std::hint::black_box(vec![1u8; BLOCK]));
        let before = anonymous();
        let blocks: Vec<Vec<u8>> = (0..8).map(|_| vec![1u8; BLOCK]).collect();
        // A small one over them, so the heap could not shrink either.
        let small = std::hint::black_box(vec![1u8; 1024]);
        assert!(anonymous() > before + 7 * BLOCK);
        drop(std::hint::black_box(blocks));
        assert!(anonymous() < before + BLOCK, "the blocks stay");
        drop(small);
    }
}
