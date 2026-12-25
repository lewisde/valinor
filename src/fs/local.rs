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

#[cfg(test)]
mod tests_extra {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("valinor-fs-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn read_to_string_reads_files_and_errors_on_missing_paths() {
        let dir = temp_dir("read");
        let file = dir.join("a.txt");
        std::fs::write(&file, "héllo").unwrap();

        let transport = FSLocal;
        assert_eq!(
            smol::block_on(transport.read_to_string(&file)).unwrap(),
            "héllo"
        );
        assert!(smol::block_on(transport.read_to_string(&dir.join("missing"))).is_err());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn create_file_creates_once_and_refuses_to_overwrite() {
        let dir = temp_dir("create-file");
        let file = dir.join("new.txt");

        let transport = FSLocal;
        smol::block_on(transport.create_file(&file)).unwrap();
        assert!(file.exists());

        // `create_new` must fail instead of truncating an existing file.
        assert!(smol::block_on(transport.create_file(&file)).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rename_remove_and_dir_cleanup() {
        let dir = temp_dir("rename-remove");
        let file = dir.join("a.txt");
        std::fs::write(&file, b"data").unwrap();

        let transport = FSLocal;
        let moved = dir.join("b.txt");
        smol::block_on(transport.rename(&file, &moved)).unwrap();
        assert!(!file.exists());
        assert_eq!(std::fs::read_to_string(&moved).unwrap(), "data");

        smol::block_on(transport.remove_file(&moved)).unwrap();
        assert!(!moved.exists());

        // remove_dir_all removes a whole tree, contents included.
        let nested = dir.join("sub").join("deep");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("f.txt"), b"x").unwrap();
        let sub = dir.join("sub");
        smol::block_on(transport.remove_dir_all(&sub)).unwrap();
        assert!(!sub.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_dir_lists_the_folder_entries() {
        let dir = temp_dir("read-dir");
        std::fs::write(dir.join("a.txt"), b"").unwrap();
        std::fs::write(dir.join("b.txt"), b"").unwrap();

        let transport = FSLocal;
        let mut stream = smol::block_on(transport.read_dir(&dir)).unwrap();
        let mut names: Vec<String> = Vec::new();
        while let Some(entry) = smol::block_on(smol::stream::StreamExt::next(&mut stream)) {
            names.push(entry.unwrap().file_name().to_string_lossy().into_owned());
        }
        names.sort();
        assert_eq!(names, vec!["a.txt".to_string(), "b.txt".to_string()]);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
