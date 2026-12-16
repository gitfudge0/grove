//! Local, temporary copies of verified remote deliverables. They never join
//! the local session inventory or inherit a host path.
use super::{files, Artifact, FileOpening, Target};
use std::{io::Write, path::Path, sync::Arc};

impl Artifact {
    /// Use the same validated format for the action label and the eventual handoff.
    pub fn download_opening(extension: &str) -> Option<FileOpening> {
        if extension.is_empty() || !extension.bytes().all(|b| b.is_ascii_lowercase()) {
            return None;
        }
        files::format(Path::new(&format!("Artifact.{extension}"))).map(|(_, opening)| opening)
    }

    /// Keep the returned directory alive for as long as a viewer may need the file.
    pub fn downloaded(
        title: String,
        extension: &str,
        bytes: &[u8],
    ) -> Result<(Self, FileOpening, tempfile::TempDir), String> {
        // A peer controls both strings. Only a supported format may reach the
        // OS file association, and the title is never used in a local filename.
        Self::download_opening(extension).ok_or("Unsupported artifact file type")?;
        let name = format!("Artifact.{extension}");
        let (kind, opening) =
            files::format(Path::new(&name)).ok_or("Unsupported artifact file type")?;
        let mut builder = tempfile::Builder::new();
        builder.prefix("grove-artifact-");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            builder.permissions(std::fs::Permissions::from_mode(0o700));
        }
        let dir = builder.tempdir().map_err(|e| e.to_string())?;
        let path = dir.path().join(name);
        fs_err::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .and_then(|mut file| file.write_all(bytes))
            .map_err(|e| e.to_string())?;
        let item = Self {
            delivery_links: Vec::new(),
            id: path.to_string_lossy().into_owned(),
            title,
            kind,
            project: String::new(),
            worktree: String::new(),
            conversation: String::new(),
            session_key: String::new(),
            updated_at: 0,
            content: Arc::from(""),
            target: Target::File {
                item: None,
                path,
                roots: Arc::new(vec![dir.path().to_owned()]),
            },
            series: None,
            sequence: (0, 0),
        };
        Ok((item, opening, dir))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downloaded_files_are_private_and_use_the_local_destination_policy() {
        for (ext, destination) in [
            ("csv", FileOpening::Preview),
            ("png", FileOpening::Preview),
            ("xlsx", FileOpening::External),
            ("html", FileOpening::Browser),
        ] {
            let (item, opening, dir) =
                Artifact::downloaded("../other.exe".into(), ext, b"result").unwrap();
            assert_eq!(opening, destination);
            let path = item.local_file().unwrap();
            assert_eq!(
                path,
                dir.path()
                    .canonicalize()
                    .unwrap()
                    .join(format!("Artifact.{ext}"))
            );
            assert_eq!(fs_err::read(&path).unwrap(), b"result");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(
                    fs_err::metadata(dir.path()).unwrap().permissions().mode() & 0o077,
                    0
                );
            }
            drop(dir);
            assert!(!path.exists());
        }
    }

    #[test]
    fn downloaded_file_extension_is_not_a_path_or_arbitrary_os_association() {
        for ext in [
            "",
            "../a.csv",
            r"..\a.csv",
            "txt:ads.csv",
            "md.exe",
            "sh",
            "desktop",
            "lnk",
        ] {
            assert!(Artifact::downloaded("Report".into(), ext, b"").is_err());
        }
    }
}
