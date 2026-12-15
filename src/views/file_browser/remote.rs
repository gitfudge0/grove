//! Host paths are only tree keys. Never resolve them on the controller.
use super::*;
use crate::remote::Browse;
use base64::{engine::general_purpose::STANDARD, Engine};

const INVALID: &str = "Invalid remote file response. Reopen Files to retry.";

fn child_path(parent: &str, path: String, windows: bool) -> Result<PathBuf, String> {
    // Windows hosts accept forward slashes and can return mixed separators
    // when Path::join appends the last segment to our slash-separated query.
    let path = if windows {
        path.replace('\\', "/")
    } else {
        path
    };
    let (prefix, name) = path.rsplit_once('/').unwrap_or(("", &path));
    if path.starts_with('/')
        || prefix != parent
        || name.is_empty()
        || matches!(name, "." | "..")
        || name.contains('\0')
        || Path::new(name).file_name() != Some(name.as_ref())
    {
        return Err(INVALID.into());
    }
    Ok(path.into())
}

fn next_offset(
    next: Option<usize>,
    offset: usize,
    received: usize,
) -> Result<Option<usize>, String> {
    if next.is_some_and(|n| received == 0 || offset.checked_add(received) != Some(n)) {
        return Err(INVALID.into());
    }
    Ok(next)
}

pub(super) async fn directory(source: FilesSource, path: &Path) -> Result<Vec<Entry>, String> {
    let name = path.to_str().ok_or(INVALID)?;
    let mut entries = Vec::new();
    let mut offset = 0;
    loop {
        let page = source
            .page(Browse::Directory(name.to_owned()), offset)
            .await?;
        let total = offset + page.rows.len();
        if total > MAX_DIRECTORY_ENTRIES || (total == MAX_DIRECTORY_ENTRIES && page.next.is_some())
        {
            return Err("This folder has more than 2,000 entries. Open a smaller folder.".into());
        }
        let next = next_offset(page.next, offset, page.rows.len())?;
        for (path, kind) in page.rows {
            let path = child_path(name, path, source.windows_paths())?;
            if path.file_name().is_some_and(|n| n == ".git") {
                continue;
            }
            let directory = match kind.as_str() {
                "folder" => true,
                "file" => false,
                _ => return Err(INVALID.into()),
            };
            entries.push(Entry { path, directory });
        }
        let Some(next) = next else { return Ok(entries) };
        offset = next;
    }
}

fn image_preview(encoded: String) -> Result<Content, String> {
    let bytes = STANDARD.decode(encoded).map_err(|_| INVALID)?;
    if bytes.len() as u64 > MAX_IMAGE_BYTES {
        return Err(INVALID.into());
    }
    let reader =
        image::ImageReader::with_format(std::io::Cursor::new(&bytes), image::ImageFormat::Png);
    let (w, h) = reader.into_dimensions().map_err(|_| INVALID)?;
    if w > 320 || h > 320 {
        return Err("The host image preview exceeds the thumbnail limit.".into());
    }
    Ok(Content::Image(Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::Png,
        bytes,
    ))))
}

pub(super) async fn content(source: FilesSource, path: &Path) -> Result<Content, String> {
    let name = path.to_str().ok_or(INVALID)?;
    let mut text = String::new();
    loop {
        let page = source
            .page(Browse::File(name.to_owned()), text.len())
            .await?;
        if let Some(encoded) = page.preview {
            if !text.is_empty() || page.next.is_some() {
                return Err(INVALID.into());
            }
            return image_preview(encoded);
        }
        let next = next_offset(page.next, text.len(), page.text.len())?;
        let total = text.len() + page.text.len();
        if total > MAX_FILE_BYTES as usize || (total == MAX_FILE_BYTES as usize && next.is_some()) {
            return Err("Preview unavailable: this file exceeds the 2 MiB limit.".into());
        }
        text.push_str(&page.text);
        if next.is_none() {
            return text_content(text, path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_directory_rows_remain_direct_children() {
        assert_eq!(
            child_path("src/views", r"src/views\test.rs".into(), true).unwrap(),
            Path::new("src/views/test.rs")
        );
        for name in [
            "src/..",
            "/src/a",
            "src/a/b",
            "src/.",
            "src/",
            "other/a",
            r"src\..\a",
        ] {
            assert!(child_path("src", name.into(), true).is_err());
        }
        #[cfg(unix)]
        assert_eq!(
            child_path("src", r"src/a\b".into(), false).unwrap(),
            Path::new(r"src/a\b")
        );
    }

    #[test]
    fn pagination_requires_forward_progress_and_utf8_byte_offsets() {
        assert_eq!(next_offset(Some(5), 2, "界".len()), Ok(Some(5)));
        assert!(next_offset(Some(3), 2, "界".len()).is_err());
        assert!(next_offset(Some(2), 2, 0).is_err());
        assert!(next_offset(Some(6), 2, 3).is_err());
        assert_eq!(next_offset(None, 2, 0), Ok(None));
    }
}
