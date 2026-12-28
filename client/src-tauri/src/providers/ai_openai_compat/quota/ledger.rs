use std::{fs::OpenOptions, io::Write, path::Path};

// One byte per cent, appended and synced before dispatch. Never refund uncertain
// attempts. A competing writer or an unavailable ledger must fail closed.
pub(super) fn reserve(path: &Path, cap: u32, bytes: usize, output: usize) -> bool {
    if !(1..=10000).contains(&cap) || bytes > 65536 || output > 8192 {
        return false;
    }
    // $1/M prompt and $2/M completion. Allow two tokens per serialized
    // UTF-8 byte plus 2048 for chat framing, round up to whole cents.
    let cents = (2 * bytes + 2048 + 2 * output).div_ceil(10000);
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::share_mode(&mut options, 0);
    let Ok(mut file) = options.open(path) else { return false };
    let Ok(meta) = file.metadata() else { return false };
    meta.len() <= (cap as u64).saturating_sub(cents as u64)
        && cents <= cap as usize
        && file.write_all(&vec![1; cents]).is_ok()
        && file.sync_all().is_ok()
}

/// Cents reserved so far. None = the record exists but cannot be read.
pub(super) fn reserved(path: &Path) -> Option<u64> {
    match std::fs::metadata(path) {
        Ok(meta) => Some(meta.len()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(0),
        Err(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reservations_survive_reopen_and_never_overshoot() {
        let path = std::env::temp_dir().join(format!("quota-test-{}", std::process::id()));
        assert!(!path.exists());
        assert_eq!(reserved(&path), Some(0));
        assert!(!reserve(&path, 0, 100, 1024));
        assert!(!reserve(&path, 10001, 100, 1024));
        assert!(!reserve(&path, 10, 65537, 1024));
        assert!(!reserve(&path, 1, 4000, 1024));
        assert!(reserve(&path, 3, 4000, 1024));
        assert!(!reserve(&path, 2, 100, 1024));
        assert!(reserve(&path, 3, 100, 1024));
        assert!(!reserve(&path, 3, 100, 1024));
        assert_eq!(reserved(&path), Some(3));
        assert!(!reserve(&path.join("missing"), 3, 100, 1024));
        std::fs::remove_file(path).unwrap();
    }
}
