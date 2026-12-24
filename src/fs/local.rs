use smol::fs::OpenOptions;

use super::{FSReadTransportInterface, FSTransportInterface};

pub struct FSLocal;

#[async_trait::async_trait]
impl FSReadTransportInterface for FSLocal {
    async fn read_to_string(&self, path: &std::path::Path) -> smol::io::Result<String> {
        smol::fs::read_to_string(path).await
    }
}

#[async_trait::async_trait]
impl FSTransportInterface for FSLocal {
    fn as_read(&self) -> Box<dyn FSReadTransportInterface + 'static> {
        Box::new(FSLocal)
    }

    async fn open(
        &self,
        path: &std::path::Path,
        open_options: &mut OpenOptions,
    ) -> smol::io::Result<smol::fs::File> {
        open_options.open(path).await
    }

    async fn read_dir(&self, path: &std::path::Path) -> smol::io::Result<smol::fs::ReadDir> {
        smol::fs::read_dir(path).await
    }

    async fn metadata(&self, path: &std::path::Path) -> smol::io::Result<std::fs::Metadata> {
        smol::fs::metadata(path).await
    }

    async fn canonicalize(&self, path: &std::path::Path) -> smol::io::Result<std::path::PathBuf> {
        smol::fs::canonicalize(path).await
    }

    async fn create_dir_all(&self, path: &std::path::Path) -> smol::io::Result<()> {
        smol::fs::create_dir_all(path).await
    }

    async fn create_file(&self, path: &std::path::Path) -> smol::io::Result<()> {
        smol::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .await?;
        Ok(())
    }

    async fn remove_file(&self, path: &std::path::Path) -> smol::io::Result<()> {
        smol::fs::remove_file(path).await
    }

    async fn remove_dir_all(&self, path: &std::path::Path) -> smol::io::Result<()> {
        smol::fs::remove_dir_all(path).await
    }

    async fn rename(&self, from: &std::path::Path, to: &std::path::Path) -> smol::io::Result<()> {
        smol::fs::rename(from, to).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("valinor-fs-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn metadata_reports_files_folders_and_missing_paths() {
        let dir = temp_dir("metadata");
        let file = dir.join("a.txt");
        std::fs::write(&file, b"hello").unwrap();

        let transport = FSLocal;
        assert!(smol::block_on(transport.metadata(&file)).unwrap().is_file());
        assert!(smol::block_on(transport.metadata(&dir)).unwrap().is_dir());
        assert!(smol::block_on(transport.metadata(&dir.join("missing"))).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
