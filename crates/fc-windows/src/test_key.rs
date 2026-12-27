//! Disposable registry keys under `HKCU` for tests.

use std::ops::Deref;

use windows_registry::{CURRENT_USER, Key};

const ROOT: &str = r"Software\FileConverter.Tests";

#[derive(Debug)]
pub(crate) struct TestKey {
    key: Key,
    path: String,
}

impl TestKey {
    pub(crate) fn new(name: &str) -> Self {
        let path = format!(r"{ROOT}\{name}-{}", std::process::id());
        let _ = CURRENT_USER.remove_tree(&path);
        let key = CURRENT_USER.create(&path).expect("test key");
        Self { key, path }
    }
}

impl Deref for TestKey {
    type Target = Key;

    fn deref(&self) -> &Key {
        &self.key
    }
}

impl Drop for TestKey {
    fn drop(&mut self) {
        // Best effort clean-up of the test hive.
        let _ = CURRENT_USER.remove_tree(&self.path);
    }
}
