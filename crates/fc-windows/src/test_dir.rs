//! Disposable directories for tests.

use std::path::PathBuf;

#[derive(Debug)]
pub(crate) struct TestDir(PathBuf);

impl TestDir {
    pub(crate) fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("fc-windows-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&path).expect("test directory");
        Self(path)
    }

    pub(crate) fn join(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        // Best effort: the directory is under the temporary folder.
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
