use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};

fn lock_path() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map_or_else(std::env::temp_dir, PathBuf::from)
        .join("kingsmerchant.lock")
}

/// The lock lasts as long as the returned file; `None` means another copy holds it.
pub(crate) fn acquire() -> io::Result<Option<File>> {
    acquire_at(&lock_path())
}

fn acquire_at(path: &Path) -> io::Result<Option<File>> {
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(err)) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_copy_holds_the_lock_until_it_ends() {
        let path = std::env::temp_dir().join(format!("km-lock-{}", std::process::id()));
        let first = acquire_at(&path).unwrap();
        assert!(first.is_some());
        assert!(acquire_at(&path).unwrap().is_none());
        drop(first);
        assert!(acquire_at(&path).unwrap().is_some());
        std::fs::remove_file(&path).unwrap();
    }
}
