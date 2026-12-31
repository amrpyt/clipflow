//! A file that is deleted when its owner goes out of scope.

pub(super) struct TempFile(pub Option<std::path::PathBuf>);

impl Drop for TempFile {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}
