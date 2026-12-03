//! Test-only helpers (compiled under `cfg(test)`).

use std::path::PathBuf;

/// Fresh, unpredictable temp directory for one test.
///
/// A predictable name in shared temporary storage can be pre-created as a
/// symlink by another local user and redirect file creation. The nonce makes
/// the path unguessable per run; production code paths use `create_new`.
pub fn temp_dir(label: &str) -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("toyobd1-{label}-{}-{nonce}", std::process::id()))
}
