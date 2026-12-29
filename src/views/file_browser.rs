//! Session-owned, read-only checkout browsing. Disk work is bounded and never blocks paint.
mod explorer_slot;
mod remote;
use super::{
    components::{
        header_control_frame, header_control_with_label_tooltip, project_field_well,
        transcript_action,
    },
    rpx,
    tokens::*,
};
use crate::views::shell::machines::fleet::FilesSource;
use crate::{icons::icon, theme as c};
use gpui::{
    div, prelude::*, AnyElement, App, Context, FocusHandle, Focusable, ScrollHandle, SharedString,
    Window,
};
use gpui_component::text::TextView;
use std::{
    collections::{HashMap, HashSet},
    io::Read,
    path::{Path, PathBuf},
    sync::Arc,
};

pub(super) const EXPLORER_WIDTH: f32 = 280.;
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_IMAGE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_DIRECTORY_ENTRIES: usize = 2000;
const SOURCE_LINE_HEIGHT: f32 = 20.;
const TREE_ROW_H: f32 = CONTROL_H + SPACE_XS;
const TREE_HEADER_H: f32 = 42.;
const TREE_STEP: f32 = 14.;
const MAX_TREE_INDENT: usize = 7;

/// Let the stem yield first, keeping a short distinguishing tail with the extension.
/// Match web/files.js. A leading dot alone does not introduce an extension.
fn filename_parts(name: &str) -> (&str, &str) {
    let Some(dot) = name.rfind('.').filter(|&dot| dot > 0) else {
        return (name, "");
    };
    let split = name[..dot]
        .rfind('_')
        .filter(|&i| i > 0 && name[i..].chars().count() <= 12)
        .unwrap_or(dot);
    name.split_at(split)
}

#[derive(Clone, Debug)]
pub(super) struct FileTarget {
    pub path: PathBuf,
    pub line: Option<usize>,
    /// Only an explicitly activated transcript link may read outside the checkout.
    pub transcript_link: bool,
}

impl FileTarget {
    pub(super) fn is_html(&self) -> bool {
        crate::platform::inline_html::is_html_path(&self.path)
    }
}

/// Assistant-authored sandbox links wrap local absolute paths, not remote
/// authorities or paths relative to the session checkout.
pub(super) fn local_link_destination(target: &str) -> Option<&str> {
    let Some(path) = target.strip_prefix("sandbox:") else {
        return Some(target);
    };
    (path
        .strip_prefix('/')
        .is_some_and(|rest| !rest.is_empty() && !rest.starts_with(['/', '\\']))
        || (cfg!(windows)
            && path.as_bytes().get(1) == Some(&b':')
            && Path::new(path).is_absolute()))
    .then_some(path)
}

/// Recognize local references without ever interpreting a URL fragment as a disk path.
pub(super) fn local_target(target: &str, cwd: &Path) -> Option<FileTarget> {
    use gpui::http_client::Url;
    let target = local_link_destination(target)?;
    if target.starts_with("//") || target.starts_with('#') || target.is_empty() {
        return None;
    }
    let (target, fragment) = target
        .split_once('#')
        .map_or((target, None), |(path, fragment)| (path, Some(fragment)));
    let (target, colon_line) = target
        .rsplit_once(':')
        .filter(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        .map_or((target, None), |(p, n)| (p, n.parse::<usize>().ok()));
    // A final numeric pair is line:column; the viewer focuses the whole source line.
    let (target, colon_line) = if colon_line.is_some() {
        target
            .rsplit_once(':')
            .filter(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            .map_or((target, colon_line), |(path, line)| {
                (path, line.parse::<usize>().ok())
            })
    } else {
        (target, colon_line)
    };
    let mut url = if target.starts_with('/') {
        Url::parse(&format!("file://{target}")).ok()?
    } else if Path::new(target).is_absolute() {
        let (path, query) = target
            .split_once('?')
            .map_or((target, None), |(path, query)| (path, Some(query)));
        let mut url = Url::from_file_path(path).ok()?;
        url.set_query(query);
        url
    } else if target.starts_with("file:") {
        Url::parse(target).ok()?
    } else if Url::parse(target).is_ok() {
        return None;
    } else {
        Url::from_directory_path(cwd).ok()?.join(target).ok()?
    };
    url.set_fragment(fragment);
    if url.scheme() != "file" {
        return None;
    }
    let line = url
        .fragment()
        .and_then(|f| {
            f.trim_start_matches('L')
                .split(['-', ':', 'C'])
                .next()?
                .parse()
                .ok()
        })
        .or(colon_line)
        .filter(|n| *n > 0);
    Some(FileTarget {
        path: url.to_file_path().ok()?,
        line,
        transcript_link: true,
    })
}

fn checked_path(root: &Path, path: &Path) -> Result<PathBuf, String> {
    let root = root
        .canonicalize()
        .map_err(|e| format!("Checkout unavailable: {e}"))?;
    let path = path
        .canonicalize()
        .map_err(|e| format!("File unavailable: {e}"))?;
    if !path.starts_with(root) {
        return Err("This file is outside the selected checkout.".into());
    }
    Ok(path)
}

#[derive(Clone, PartialEq, Eq)]
struct Entry {
    path: PathBuf,
    directory: bool,
}
fn read_directory(root: &Path, path: &Path) -> Result<Vec<Entry>, String> {
    let path = checked_path(root, path)?;
    let mut entries = Vec::new();
    for item in fs_err::read_dir(path)
        .map_err(|e| e.to_string())?
        .take(MAX_DIRECTORY_ENTRIES + 1)
    {
        if entries.len() == MAX_DIRECTORY_ENTRIES {
            return Err("This folder has more than 2,000 entries. Open a smaller folder.".into());
        }
        let item = item.map_err(|e| e.to_string())?;
        if item.file_name() == ".git" {
            continue;
        }
        // Do not follow symlink directories, avoiding cycles and checkout escapes.
        let metadata = item.file_type().map_err(|e| e.to_string())?;
        entries.push(Entry {
            path: item.path(),
            directory: metadata.is_dir(),
        });
    }
    entries.sort_by(|a, b| {
        b.directory
            .cmp(&a.directory)
            .then_with(|| a.path.file_name().cmp(&b.path.file_name()))
    });
    Ok(entries)
}

enum Content {
    Loading,
    Text {
        text: SharedString,
        language: &'static str,
        source_body: SharedString,
        gutter: SharedString,
        lines: usize,
    },
    Image(Arc<gpui::Image>),
    Error(String),
}
impl Content {
    fn text(text: SharedString, language: &'static str) -> Self {
        let fence = "`".repeat(
            text.split(|c| c != '`')
                .map(str::len)
                .max()
                .unwrap_or(0)
                .max(2)
                + 1,
        );
        let source_body = format!("{fence}{language}\n{text}\n{fence}").into();
        let lines = text.split('\n').count();
        let gutter = (1..=lines)
            .map(|n| n.to_string())
            .collect::<Vec<_>>()
            .join("\n")
            .into();
        Self::Text {
            text,
            language,
            source_body,
            gutter,
            lines,
        }
    }
}
fn language(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "rs" => "rust",
        "js" | "jsx" | "mjs" | "cjs" => "javascript",
        "ts" | "tsx" => "typescript",
        "json" => "json",
        "toml" => "toml",
        "md" | "markdown" => "markdown",
        "py" => "python",
        "go" => "go",
        "sh" | "bash" | "zsh" => "bash",
        "html" | "htm" => "html",
        "css" => "css",
        "yaml" | "yml" => "yaml",
        "xml" | "svg" => "xml",
        "c" | "h" => "c",
        "cpp" | "hpp" | "cc" => "cpp",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "swift" => "swift",
        "sql" => "sql",
        "rb" => "ruby",
        _ => "plain",
    }
}
fn read_content(root: &Path, path: &Path, transcript_link: bool) -> Result<Content, String> {
    let path = if transcript_link {
        path.canonicalize()
            .map_err(|e| format!("File unavailable: {e}"))?
    } else {
        checked_path(root, path)?
    };
    if !fs_err::metadata(&path)
        .map_err(|e| e.to_string())?
        .is_file()
    {
        return Err("Choose a regular file to preview.".into());
    }
    let mut file = fs_err::File::open(&path).map_err(|e| e.to_string())?;
    let metadata = file.metadata().map_err(|e| e.to_string())?;
    if !metadata.is_file() {
        return Err("Choose a regular file to preview.".into());
    }
    let image_format = match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => Some(gpui::ImageFormat::Png),
        "jpg" | "jpeg" => Some(gpui::ImageFormat::Jpeg),
        "gif" => Some(gpui::ImageFormat::Gif),
        "webp" => Some(gpui::ImageFormat::Webp),
        _ => None,
    };
    let limit = if image_format.is_some() {
        MAX_IMAGE_BYTES
    } else {
        MAX_FILE_BYTES
    };
    if metadata.len() > limit {
        return Err(format!(
            "Preview unavailable: this file exceeds the {} MiB limit.",
            limit / (1024 * 1024)
        ));
    }
    let mut bytes = Vec::new();
    file.by_ref()
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit {
        return Err(
            "The file grew beyond the preview limit. Try again after it stops changing.".into(),
        );
    }
    if let Some(format) = image_format {
        // Reject oversized decoded images before handing data to the renderer.
        let reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .map_err(|e| e.to_string())?;
        let (w, h) = reader.into_dimensions().map_err(|e| e.to_string())?;
        if u64::from(w) * u64::from(h) > 40_000_000 {
            return Err("Image preview exceeds the 40 megapixel limit.".into());
        }
        return Ok(Content::Image(Arc::new(gpui::Image::from_bytes(
            format, bytes,
        ))));
    }
    if bytes.contains(&0) {
        return Err("Preview unavailable for binary files.".into());
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| "Preview unavailable: this file is not UTF-8 text.".to_owned())?;
    text_content(text, &path)
}

fn text_content(text: String, path: &Path) -> Result<Content, String> {
    if text.lines().count() > 20_000 {
        return Err("Preview unavailable: this file has more than 20,000 lines.".into());
    }
    Ok(Content::text(text.into(), language(path)))
}

pub(super) enum FileBrowserEvent {
    Opened,
    Closed,
}
#[derive(Clone)]
struct ExplorerEntry {
    path: PathBuf,
    directory: bool,
    depth: usize,
}
enum ExplorerRow {
    File(ExplorerEntry),
    Message(String, bool),
}

pub(super) struct FileBrowser {
    pub(super) root: PathBuf,
    artifact: Option<(
        grove_core::artifacts::Artifact,
        gpui::Entity<crate::entities::toast::ToastState>,
    )>,
    directories: HashMap<PathBuf, Result<Arc<Vec<Entry>>, String>>,
    expanded: HashSet<PathBuf>,
    pending: HashMap<PathBuf, gpui::Task<()>>,
    content_task: Option<gpui::Task<()>>,
    remote: Option<FilesSource>,
    refresh_cursor: usize,
    pub target: Option<FileTarget>,
    content: Content,
    pub visible: bool,
    source: bool,
    generation: u64,
    root_generation: u64,
    focus: FocusHandle,
    back_focus: FocusHandle,
    source_focus: FocusHandle,
    browser_focus: FocusHandle,
    refresh_task: Option<gpui::Task<()>>,
    explorer_seen: std::time::Instant,
    return_focus: Option<FocusHandle>,
    row_focus: HashMap<PathBuf, FocusHandle>,
    explorer_revealed_focus: Option<(PathBuf, gpui::Pixels, gpui::Size<gpui::Pixels>)>,
    explorer_rows: Option<Arc<Vec<ExplorerRow>>>,
    scroll: ScrollHandle,
    explorer_scroll: ScrollHandle,
    pending_line: Option<usize>,
}
impl gpui::EventEmitter<FileBrowserEvent> for FileBrowser {}
impl FileBrowser {
    pub fn new(root: PathBuf, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_source(root, None, cx)
    }
    pub(super) fn remote(
        source: FilesSource,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_source(PathBuf::new(), Some(source), cx)
    }
    fn with_source(root: PathBuf, remote: Option<FilesSource>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            artifact: None,
            root: root.clone(),
            directories: HashMap::new(),
            expanded: HashSet::from([root.clone()]),
            pending: HashMap::new(),
            content_task: None,
            remote,
            refresh_cursor: 0,
            target: None,
            content: Content::Loading,
            visible: false,
            source: false,
            generation: 0,
            root_generation: 0,
            focus: cx.focus_handle(),
            back_focus: cx.focus_handle(),
            source_focus: cx.focus_handle(),
            browser_focus: cx.focus_handle(),
            refresh_task: None,
            explorer_seen: std::time::Instant::now(),
            return_focus: None,
            row_focus: HashMap::new(),
            explorer_revealed_focus: None,
            explorer_rows: None,
            scroll: ScrollHandle::new(),
            explorer_scroll: ScrollHandle::new(),
            pending_line: None,
        };
        this.load_directory(root, cx);
        this
    }
    pub(super) fn artifact(
        path: PathBuf,
        artifact: grove_core::artifacts::Artifact,
        toast: gpui::Entity<crate::entities::toast::ToastState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut viewer = Self::new(path.parent().unwrap_or(&path).to_owned(), window, cx);
        viewer.artifact = Some((artifact, toast));
        viewer.open(
            FileTarget {
                path,
                line: None,
                transcript_link: false,
            },
            window,
            cx,
        );
        viewer
    }
    fn external_label(&self) -> Option<&'static str> {
        if self.remote.is_some() {
            return None;
        }
        if self.target.as_ref().is_some_and(FileTarget::is_html) {
            Some("Open in browser")
        } else {
            self.artifact.as_ref().map(|(item, _)| {
                if item.kind == "Spreadsheet" {
                    "Open in spreadsheet app"
                } else {
                    "Open externally"
                }
            })
        }
    }
    fn open_externally(&self, cx: &mut Context<Self>) {
        if self.remote.is_some() {
            return;
        }
        if let Some((item, toast)) = &self.artifact {
            let opening = if self.target.as_ref().is_some_and(FileTarget::is_html) {
                grove_core::artifacts::FileOpening::Browser
            } else {
                grove_core::artifacts::FileOpening::External
            };
            super::artifact_open::open_file(item.clone(), opening, toast.clone(), cx);
            return;
        }
        let Some(target) = self.target.as_ref().filter(|target| target.is_html()) else {
            return;
        };
        let Ok(url) = gpui::http_client::Url::from_file_path(&target.path) else {
            return;
        };
        cx.spawn(async move |_, _| {
            if let Err(error) = crate::platform::inline_html::open_in_browser(url.to_string()).await
            {
                eprintln!("Couldn’t open in browser: {error}");
            }
        })
        .detach();
    }

    #[cfg(test)]
    pub fn loaded_text(&self) -> Option<&str> {
        match &self.content {
            Content::Text { text, .. } => Some(text.as_ref()),
            _ => None,
        }
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn explorer_row_bounds(&self, path: &str) -> gpui::Bounds<gpui::Pixels> {
        let index = self
            .explorer_rows
            .as_ref()
            .unwrap()
            .iter()
            .position(|row| matches!(row, ExplorerRow::File(entry) if entry.path.ends_with(path)))
            .unwrap_or_else(|| panic!("missing explorer entry {path}"));
        let bounds = self.explorer_scroll.bounds_for_item(index).unwrap();
        assert!(self.explorer_scroll.bounds().contains(&bounds.center()));
        bounds
    }

    pub fn set_root(&mut self, root: PathBuf, cx: &mut Context<Self>) {
        if self.remote.is_some() || self.root == root {
            return;
        }
        self.root.clone_from(&root);
        self.root_generation = self.root_generation.wrapping_add(1);
        self.generation = self.generation.wrapping_add(1);
        self.visible = false;
        self.target = None;
        self.return_focus = None;
        self.directories.clear();
        self.pending.clear();
        self.content_task = None;
        self.expanded = HashSet::from([root.clone()]);
        self.row_focus.clear();
        self.explorer_revealed_focus = None;
        self.explorer_rows = None;
        self.load_directory(root, cx);
        cx.notify();
    }
    fn load_directory(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.pending.contains_key(&path) {
            return;
        }
        let root = self.root.clone();
        let generation = self.root_generation;
        let requested = path.clone();
        let source = self.remote.clone();
        let work = cx.background_executor().spawn(async move {
            match source {
                Some(source) => remote::directory(source, &path).await,
                None => read_directory(&root, &path),
            }
        });
        // The generation belongs to this entity/root; a removed browser cannot receive results.
        let key = requested.clone();
        let task = cx.spawn(async move |this, cx| {
            let result = work.await.map(Arc::new);
            let _ = this.update(cx, |this, cx| {
                if this.root_generation == generation {
                    this.pending.remove(&requested);
                    if this.directories.get(&requested) != Some(&result) {
                        this.directories.insert(requested, result);
                        this.explorer_rows = None;
                        cx.notify();
                    }
                }
            });
        });
        self.pending.insert(key, task);
    }
    fn reveal_local_target(&mut self, target: &mut FileTarget, cx: &mut Context<Self>) {
        if let Ok(path) = checked_path(&self.root, &target.path) {
            target.path.clone_from(&path);
            if let Ok(root) = self.root.canonicalize() {
                for parent in path
                    .ancestors()
                    .skip(1)
                    .take_while(|p| p.starts_with(&root))
                {
                    if self.expanded.insert(parent.to_path_buf()) {
                        self.explorer_rows = None;
                    }
                    self.load_directory(parent.to_path_buf(), cx);
                }
            }
        }
    }
    pub fn open(&mut self, mut target: FileTarget, window: &mut Window, cx: &mut Context<Self>) {
        if !self.visible {
            self.return_focus = window.focused(cx);
        }
        // Reveal checkout files using the same canonical paths as directory rows.
        // Explicit outside-checkout links never broaden the explorer root.
        if self.remote.is_none() {
            self.reveal_local_target(&mut target, cx);
        }
        self.visible = true;
        // Rendering host Markdown as rich text would allow host-authored image
        // paths and file links to be resolved on this computer.
        self.source = self.remote.is_some() || target.line.is_some();
        self.pending_line = target.line;
        self.generation = self.generation.wrapping_add(1);
        let generation = self.generation;
        self.target = Some(target.clone());
        self.content = Content::Loading;
        self.scroll
            .set_offset(gpui::point(gpui::px(0.), gpui::px(0.)));
        let root = self.root.clone();
        let path = target.path.clone();
        let source = self.remote.clone();
        let work = cx.background_executor().spawn(async move {
            match source {
                Some(source) => remote::content(source, &path).await,
                None => read_content(&root, &path, target.transcript_link),
            }
        });
        self.content_task = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                if this.generation == generation {
                    this.content = result.unwrap_or_else(Content::Error);
                    cx.notify();
                }
            });
        }));
        self.focus.focus(window, cx);
        cx.emit(FileBrowserEvent::Opened);
        cx.notify();
    }
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.artifact.is_some() {
            window.remove_window();
            return;
        }
        self.visible = false;
        self.content_task = None;
        if let Some(focus) = self.return_focus.take() {
            focus.focus(window, cx);
        }
        cx.emit(FileBrowserEvent::Closed);
        cx.notify();
    }
    fn toggle_directory(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        self.explorer_rows = None;
        if !self.expanded.remove(&path) {
            self.expanded.insert(path.clone());
            self.load_directory(path, cx);
        }
        cx.notify();
    }
    fn collect_explorer_rows(&self, path: &Path, depth: usize, rows: &mut Vec<ExplorerRow>) {
        match self.directories.get(path) {
            None => rows.push(ExplorerRow::Message("Loading files…".into(), false)),
            Some(Err(error)) => rows.push(ExplorerRow::Message(error.clone(), true)),
            Some(Ok(entries)) if entries.is_empty() && self.remote.is_some() => {
                rows.push(ExplorerRow::Message("Empty folder".into(), false));
            }
            Some(Ok(entries)) => {
                for entry in entries.iter() {
                    rows.push(ExplorerRow::File(ExplorerEntry {
                        path: entry.path.clone(),
                        directory: entry.directory,
                        depth,
                    }));
                    if entry.directory && self.expanded.contains(&entry.path) {
                        self.collect_explorer_rows(&entry.path, depth + 1, rows);
                    }
                }
            }
        }
    }
    fn render_explorer_row(&mut self, entry: &ExplorerEntry, cx: &mut Context<Self>) -> AnyElement {
        let name = entry
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let expanded = self.expanded.contains(&entry.path);
        let focus = self
            .row_focus
            .entry(entry.path.clone())
            .or_insert_with(|| cx.focus_handle().tab_stop(true).tab_index(0))
            .clone();
        let path = entry.path.clone();
        let keyboard_path = path.clone();
        let directory = entry.directory;
        let mouse_focus = focus.clone();
        let selected = self
            .target
            .as_ref()
            .is_some_and(|target| target.path == path);
        let (glyph, color) = file_icon(&path, directory, expanded);
        let depth = entry.depth.min(MAX_TREE_INDENT);
        let inset = SPACE_LG + depth as f32 * TREE_STEP;
        let (stem, suffix) = if directory {
            (name.as_str(), "")
        } else {
            filename_parts(&name)
        };
        let label = div()
            .flex()
            .flex_1()
            .min_w_0()
            .child(div().min_w_0().truncate().child(stem.to_owned()))
            .when(!suffix.is_empty(), |d| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .max_w(gpui::relative(0.7))
                        .truncate()
                        .child(suffix.to_owned()),
                )
            });
        let full_name = name.clone();
        let row = header_control_frame(
            SharedString::from(format!("file-row-{}", path.display())),
            SharedString::from(name.clone()),
            c::BG_HOVER(),
        )
        .debug_selector(move || format!("file-row-{name}"))
        .track_focus(&focus)
        .tab_index(0)
        .focus_visible(|s| s.bg(c::BG_HOVER()))
        .w_full()
        .relative()
        .h(rpx(TREE_ROW_H))
        .pl(rpx(if directory {
            inset
        } else {
            inset + ICON_SM + SPACE_MD
        }))
        .pr(rpx(SPACE_LG))
        .gap(rpx(SPACE_MD))
        .text_size(rpx(TEXT_SMALL))
        .text_color(c::FG())
        .justify_start()
        .tooltip(move |window, cx| {
            super::components::tooltip(full_name.clone(), window).build(window, cx)
        })
        .when(selected, |row| row.bg(c::BG_HOVER()))
        .when(selected || expanded, |row| {
            row.font_weight(gpui::FontWeight::MEDIUM)
        })
        .children((0..depth).map(|level| {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(rpx(SPACE_LG + ICON_SM / 2. + level as f32 * TREE_STEP))
                .border_l_1()
                .border_color(c::BORDER())
        }))
        .when(directory, |row| {
            row.aria_expanded(expanded).child(icon(
                if expanded { "chev-down" } else { "chev-right" },
                ICON_SM,
                c::FG_DIM(),
            ))
        })
        .child(icon(glyph, ICON_MD, color))
        .child(label)
        .on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| {
            mouse_focus.focus(window, cx);
        })
        .on_click(cx.listener(move |this, _, window, cx| {
            if directory {
                this.toggle_directory(path.clone(), cx);
            } else {
                this.open(
                    FileTarget {
                        path: path.clone(),
                        line: None,
                        transcript_link: false,
                    },
                    window,
                    cx,
                );
            }
        }))
        .on_key_down(
            cx.listener(move |this, event: &gpui::KeyDownEvent, window, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") && !event.is_held {
                    if directory {
                        this.toggle_directory(keyboard_path.clone(), cx);
                    } else {
                        this.open(
                            FileTarget {
                                path: keyboard_path.clone(),
                                line: None,
                                transcript_link: false,
                            },
                            window,
                            cx,
                        );
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }),
        );
        row.into_any_element()
    }
    fn rows(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let rows = if let Some(rows) = &self.explorer_rows {
            rows.clone()
        } else {
            let mut rows = Vec::new();
            self.collect_explorer_rows(&self.root, 0, &mut rows);
            let rows = Arc::new(rows);
            self.explorer_rows = Some(rows.clone());
            rows
        };
        let live: HashSet<_> = rows
            .iter()
            .filter_map(|row| match row {
                ExplorerRow::File(entry) => Some(entry.path.clone()),
                ExplorerRow::Message(..) => None,
            })
            .collect();
        self.row_focus.retain(|path, _| live.contains(path));
        if self
            .explorer_revealed_focus
            .as_ref()
            .is_some_and(|(path, _, _)| {
                self.row_focus
                    .get(path)
                    .is_none_or(|focus| !focus.is_focused(window))
            })
        {
            self.explorer_revealed_focus = None;
        }
        rows.iter().map(|row| match row {
            ExplorerRow::Message(text, error) => div().px(rpx(SPACE_LG)).text_color(if *error { c::FORM_ERROR() } else { c::FG_DIM() }).child(text.clone()).into_any_element(),
            ExplorerRow::File(entry) => {
                let focus = self.row_focus.entry(entry.path.clone()).or_insert_with(|| cx.focus_handle().tab_stop(true).tab_index(0)).clone();
                if focus.is_focused(window) {
                    let signature = (entry.path.clone(), window.rem_size(), self.explorer_scroll.bounds().size);
                    if self.explorer_revealed_focus.as_ref() != Some(&signature) {
                    if let Some(index) = rows.iter().position(|row| matches!(row, ExplorerRow::File(other) if other.path == entry.path)) {
                        self.explorer_scroll.scroll_to_item(index);
                        self.explorer_revealed_focus = Some(signature);
                    }
                    }
                }
                explorer_slot::ExplorerSlot::new(cx.entity().downgrade(), entry.clone(), focus).into_any_element()
            }
        }).collect()
    }
    pub fn explorer(
        &mut self,
        project: String,
        worktree: String,
        in_pane: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.explorer_seen = std::time::Instant::now();
        if self.refresh_task.is_none() {
            // Poll only expanded directories while the explorer is being displayed.
            // Retaining the task cancels it with the browser; root generations reject stale reads.
            let window_handle = window.window_handle();
            self.refresh_task = Some(cx.spawn(async move |this, cx| loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
                let focused = window_handle
                    .update(cx, |_, window, _| window.is_window_active())
                    .unwrap_or(false);
                if !focused {
                    let _ = this.update(cx, |this, _| this.refresh_task = None);
                    break;
                }
                let active = this
                    .update(cx, |this, cx| {
                        if this.explorer_seen.elapsed() > std::time::Duration::from_secs(2) {
                            this.refresh_task = None;
                            return false;
                        }
                        if this.remote.is_some() {
                            // Rotate through visible folders instead of filling the
                            // worker queue with concurrent refreshes on slow links.
                            if this.pending.is_empty() {
                                let paths: Vec<_> = this
                                    .expanded
                                    .iter()
                                    .filter(|path| {
                                        path.as_os_str().is_empty()
                                            || this.row_focus.contains_key(*path)
                                    })
                                    .collect();
                                if !paths.is_empty() {
                                    let path = paths[this.refresh_cursor % paths.len()].clone();
                                    this.refresh_cursor = this.refresh_cursor.wrapping_add(1);
                                    this.load_directory(path, cx);
                                }
                            }
                            // Renew explorer_seen only if the owner still renders the tree.
                            cx.notify();
                        } else {
                            for path in this.expanded.clone() {
                                this.load_directory(path, cx);
                            }
                        }
                        true
                    })
                    .unwrap_or(false);
                if !active {
                    break;
                }
            }));
            if self.remote.is_none() {
                for path in self.expanded.clone() {
                    self.load_directory(path, cx);
                }
            }
        }
        let rows = self.rows(window, cx);
        let tree = if in_pane {
            div().min_w_0().flex().flex_col()
        } else {
            project_field_well(false, false).h_auto()
        };
        div()
            .debug_selector(|| "file-explorer".into())
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .when(!in_pane, |d| {
                d.bg(c::BG()).child(div().h(rpx(APPBAR_H)).flex_shrink_0())
            })
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .when(!in_pane, |d| d.p(rpx(SPACE_3XL)))
                    .flex()
                    .flex_col()
                    .child(
                        tree.debug_selector(|| "file-explorer-card".into())
                            .flex_1()
                            .min_h_0()
                            .justify_start()
                            .pb(rpx(SPACE_2XL))
                            .gap(rpx(SPACE_MD))
                            .overflow_hidden()
                            .child(
                                div()
                                    .debug_selector(|| "file-explorer-checkout".into())
                                    .px(rpx(SPACE_3XL))
                                    .h(rpx(TREE_HEADER_H))
                                    .flex_shrink_0()
                                    .border_b_1()
                                    .border_color(c::BORDER_SOFT())
                                    .flex()
                                    .items_center()
                                    .gap(rpx(SPACE_SM))
                                    .text_size(rpx(TEXT_SMALL))
                                    .child(icon("git-branch", ICON_MD, c::FG_DIM()))
                                    .child(
                                        div()
                                            .min_w_0()
                                            .truncate()
                                            .text_color(c::FG_DIM())
                                            .child(project),
                                    )
                                    .child(div().text_color(c::FG_DIM()).child("/"))
                                    .child(div().min_w_0().truncate().child(worktree)),
                            )
                            .child(
                                div()
                                    .id("file-explorer-scroll")
                                    .px(rpx(SPACE_LG))
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .track_scroll(&self.explorer_scroll)
                                    .children(rows),
                            ),
                    ),
            )
            .into_any_element()
    }
}
pub(super) fn file_icon(
    path: &Path,
    directory: bool,
    expanded: bool,
) -> (&'static str, gpui::Hsla) {
    if directory {
        return (if expanded { "folder-open" } else { "folder" }, c::AMBER());
    }
    let color = match language(path) {
        "rust" => c::AMBER(),
        "markdown" | "typescript" => c::BLUE(),
        "toml" | "json" | "yaml" => c::GREEN(),
        "python" | "javascript" => c::AMBER(),
        _ => c::FG_DIM(),
    };
    ("file", color)
}
impl Focusable for FileBrowser {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Render for FileBrowser {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.artifact.is_some() {
            if let Some(zoom) = cx.try_global::<crate::zoom::ZoomState>() {
                window.set_rem_size(gpui::px(zoom.rem_size()));
            }
        }
        let path = self.target.as_ref().map_or_default(|t| {
            t.path
                .strip_prefix(&self.root)
                .unwrap_or(&t.path)
                .display()
                .to_string()
        });
        let markdown = self.remote.is_none()
            && matches!(
                &self.content,
                Content::Text {
                    language: "markdown",
                    ..
                }
            );
        let content = match &self.content {
            Content::Loading => div()
                .p(rpx(SPACE_3XL))
                .text_color(c::FG_DIM())
                .child("Loading file…")
                .into_any_element(),
            Content::Error(error) => div()
                .p(rpx(SPACE_3XL))
                .text_color(c::FG_DIM())
                .child(error.clone())
                .into_any_element(),
            Content::Image(image) => div()
                .p(rpx(SPACE_3XL))
                .child(
                    gpui::img(image.clone())
                        .max_w_full()
                        .object_fit(gpui::ObjectFit::Contain),
                )
                .into_any_element(),
            Content::Text {
                text,
                language,
                source_body,
                gutter,
                lines,
            } => {
                let body = if *language == "markdown" && !self.source {
                    text.clone()
                } else {
                    source_body.clone()
                };
                if let Some(line) = self.pending_line.take() {
                    if *language != "markdown" || self.source {
                        let y = (line.saturating_sub(1) as f32 * SOURCE_LINE_HEIGHT)
                            .min(text.lines().count() as f32 * SOURCE_LINE_HEIGHT);
                        self.scroll.set_offset(gpui::point(
                            gpui::px(0.),
                            -rpx(y).to_pixels(window.rem_size()),
                        ));
                    }
                }
                {
                    let code = *language != "markdown" || self.source;
                    let mut style = super::codex_view::markdown_style(window);
                    if code {
                        style.code_block = div()
                            .p_0()
                            .bg(c::BG())
                            .text_color(c::FG())
                            .text_size(rpx(TEXT_CODE))
                            .line_height(rpx(SOURCE_LINE_HEIGHT))
                            .whitespace_nowrap()
                            .style()
                            .clone();
                    }
                    let view = TextView::markdown("file-content-text", body)
                        .style(style)
                        .selectable(true);
                    let selected_line = self
                        .target
                        .as_ref()
                        .and_then(|target| target.line)
                        .filter(|line| *line <= *lines);
                    let gutter = div()
                        .relative()
                        .flex_shrink_0()
                        .text_size(rpx(TEXT_CODE))
                        .line_height(rpx(SOURCE_LINE_HEIGHT))
                        .font_family(crate::fonts::MONO_FAMILY)
                        .text_color(c::FG_DIM())
                        .pr(rpx(SPACE_2XL))
                        .text_right()
                        .child(div().relative().whitespace_nowrap().child(gutter.clone()))
                        .when_some(selected_line, |gutter, line| {
                            gutter.child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right(rpx(SPACE_2XL))
                                    .top(rpx((line - 1) as f32 * SOURCE_LINE_HEIGHT))
                                    .h(rpx(SOURCE_LINE_HEIGHT))
                                    .bg(c::BG_HOVER())
                                    .text_color(c::BLUE())
                                    .child(line.to_string()),
                            )
                        });

                    div()
                        .p(rpx(SPACE_3XL))
                        .flex()
                        .items_start()
                        .when(code, |row| row.child(gutter))
                        .child(div().flex_1().min_w_0().child(view))
                        .into_any_element()
                }
            }
        };
        div()
            .id("file-viewer")
            .debug_selector(|| "file-viewer".into())
            .track_focus(&self.focus)
            .key_context("FileViewer")
            .size_full()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(c::BG())
            .occlude()
            .capture_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    this.close(window, cx);
                    window.prevent_default();
                    cx.stop_propagation();
                } else if matches!(event.keystroke.key.as_str(), "enter" | "space")
                    && !event.is_held
                {
                    if this.back_focus.is_focused(window) {
                        this.close(window, cx);
                        window.prevent_default();
                        cx.stop_propagation();
                    } else if this.browser_focus.is_focused(window) {
                        this.open_externally(cx);
                        window.prevent_default();
                        cx.stop_propagation();
                    } else if this.source_focus.is_focused(window) {
                        this.source = !this.source;
                        cx.notify();
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                } else if event.keystroke.key == "tab" {
                    if this.remote.is_none()
                        && matches!(
                            &this.content,
                            Content::Text {
                                language: "markdown",
                                ..
                            }
                        )
                        && !this.source_focus.is_focused(window)
                        && !this.browser_focus.is_focused(window)
                    {
                        this.source_focus.focus(window, cx);
                    } else if this.external_label().is_some()
                        && !this.browser_focus.is_focused(window)
                    {
                        this.browser_focus.focus(window, cx);
                    } else {
                        this.back_focus.focus(window, cx);
                    }
                    window.prevent_default();
                    cx.stop_propagation();
                }
            }))
            .child(
                super::components::content_header()
                    .debug_selector(|| "file-viewer-header".into())
                    .px(rpx(SPACE_LG))
                    .py(rpx(SPACE_LG))
                    .child(
                        header_control_with_label_tooltip(
                            "file-back",
                            if self.artifact.is_some() {
                                "Back to artifacts"
                            } else if self.remote.as_ref().is_some_and(|s| !s.in_session()) {
                                "Back to Home"
                            } else {
                                "Back to conversation"
                            },
                        )
                        .debug_selector(|| "file-viewer-back".into())
                        .track_focus(&self.back_focus)
                        .tab_index(0)
                        .focus_visible(|s| s.bg(c::BG_HOVER()))
                        .child(icon("arrow-left", ICON_SM, c::FG_DIM()))
                        .on_click(cx.listener(|this, _, window, cx| this.close(window, cx))),
                    )
                    .child(
                        div()
                            .id("file-viewer-path")
                            .debug_selector(|| "file-viewer-path".into())
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(path),
                    )
                    .when_some(self.external_label(), |row, label| {
                        row.child(
                            header_control_with_label_tooltip("file-browser-open", label)
                                .child(icon("external-link", ICON_SM, c::FG_DIM()))
                                .debug_selector(|| "file-viewer-browser".into())
                                .track_focus(&self.browser_focus)
                                .tab_index(0)
                                .focus_visible(|s| s.bg(c::BG_HOVER()))
                                .on_click(cx.listener(|this, _, _, cx| this.open_externally(cx))),
                        )
                    })
                    .when(markdown, |row| {
                        row.child(
                            transcript_action(
                                "file-source",
                                if self.source { "Preview" } else { "Source" },
                                false,
                                window,
                                cx,
                            )
                            .icon(
                                gpui_component::Icon::default()
                                    .path(if self.source {
                                        "icons/eye.svg"
                                    } else {
                                        "icons/file.svg"
                                    })
                                    .size(rpx(ICON_SM)),
                            )
                            .debug_selector(|| "file-viewer-source".into())
                            .with_focus_handle(self.source_focus.clone())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.source = !this.source;
                                cx.notify();
                            })),
                        )
                    }),
            )
            .child(
                div()
                    .id("file-content-scroll")
                    .debug_selector(|| "file-content-scroll".into())
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .overflow_x_scroll()
                    .track_scroll(&self.scroll)
                    .child(content),
            )
            .child(
                div()
                    .px(rpx(SPACE_2XL))
                    .py(rpx(SPACE_SM))
                    .text_size(rpx(TEXT_MICRO))
                    .text_color(c::FG_DIM())
                    .child(format!(
                        "{} · Read-only{}",
                        self.target.as_ref().map_or("File", |t| language(&t.path)),
                        self.target
                            .as_ref()
                            .and_then(|t| t.line)
                            .map_or(String::new(), |n| format!(" · Line {n}"))
                    )),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filenames_keep_distinguishing_endings() {
        for (name, tail) in [
            ("conversation_draft_restoration_focus.rs", "_focus.rs"),
            ("conversation_draft_restoration_restart.rs", "_restart.rs"),
            ("file.rs", ".rs"),
            ("long_extremelylongsuffix.rs", ".rs"),
            (".gitignore", ""),
            ("README", ""),
            ("文_件.txt", "_件.txt"),
        ] {
            let (stem, suffix) = filename_parts(name);
            assert_eq!(suffix, tail);
            assert_eq!(format!("{stem}{suffix}"), name);
        }
    }

    struct ExplorerFixture {
        browser: gpui::Entity<FileBrowser>,
        _observer: gpui::Subscription,
    }
    impl Render for ExplorerFixture {
        fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.browser.update(cx, |browser, cx| {
                browser.explorer("Fixture".into(), "Checkout".into(), false, window, cx)
            })
        }
    }
    #[gpui::test]
    fn explorer_virtualizes_labels_and_reveals_offscreen_keyboard_focus(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(gpui_component::init);
        let root = tempfile::tempdir().unwrap();
        for i in 0..200 {
            fs_err::write(root.path().join(format!("{i:04}.rs")), "fn main() {}\n").unwrap();
        }
        let (fixture, cx) = cx.add_window_view(|window, cx| {
            let browser = cx.new(|cx| FileBrowser::new(root.path().to_owned(), window, cx));
            let observer = cx.observe(&browser, |_, _, cx| cx.notify());
            ExplorerFixture {
                browser,
                _observer: observer,
            }
        });
        cx.simulate_resize(gpui::size(gpui::px(300.), gpui::px(260.)));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("file-row-0000.rs").is_some());
        assert!(
            cx.debug_bounds("file-row-0199.rs").is_none(),
            "offscreen labels are not materialized"
        );
        let browser = fixture.read_with(cx, |fixture, _| fixture.browser.clone());
        // Explorer rows carry canonical paths, including macOS's /private/var alias.
        let last = root.path().join("0199.rs").canonicalize().unwrap();
        cx.update(|window, cx| {
            browser.update(cx, |browser, cx| {
                assert_eq!(
                    browser.row_focus.len(),
                    200,
                    "every logical row retains Tab registration"
                );
                browser.row_focus[&last].focus(window, cx);
            });
        });
        // Focus observers run after the frame's dispatch tree is complete;
        // settle their reveal request before checking presented row geometry.
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let bounds = cx.debug_bounds("file-row-0199.rs").unwrap();
        assert!(
            bounds.top() >= gpui::px(0.) && bounds.bottom() <= gpui::px(260.),
            "focused bounds {bounds:?}; scroll {:?}",
            browser.read_with(cx, |browser, _| (
                browser.explorer_scroll.offset(),
                browser.explorer_scroll.max_offset(),
                browser.explorer_scroll.bounds_for_item(199)
            ))
        );
        cx.update(|window, _| window.set_rem_size(gpui::px(24.)));
        for _ in 0..3 {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        }
        let zoomed = cx.debug_bounds("file-row-0199.rs").unwrap();
        assert!(zoomed.top() >= gpui::px(0.) && zoomed.bottom() <= gpui::px(260.));
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        browser.read_with(cx, |browser, _| {
            assert_eq!(browser.target.as_ref().unwrap().path, last);
        });
    }

    #[gpui::test]
    fn opening_reveals_nested_checkout_files_without_expanding_outside_root(
        cx: &mut gpui::TestAppContext,
    ) {
        cx.update(gpui_component::init);
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let nested = root.join("src/views");
        fs_err::create_dir_all(&nested).unwrap();
        let file = nested.join("example.rs");
        fs_err::write(&file, "example").unwrap();
        let outside = tempfile::NamedTempFile::new().unwrap();
        let (browser, cx) =
            cx.add_window_view(|window, cx| FileBrowser::new(root.clone(), window, cx));
        cx.update(|window, cx| {
            browser.update(cx, |browser, cx| {
                browser.open(
                    local_target(file.to_str().unwrap(), &root).unwrap(),
                    window,
                    cx,
                );
                assert!(browser.expanded.contains(&root.join("src")));
                assert!(browser.expanded.contains(&nested));
                assert_eq!(browser.target.as_ref().unwrap().path, file);
                let expanded = browser.expanded.clone();
                browser.open(
                    local_target(outside.path().to_str().unwrap(), &root).unwrap(),
                    window,
                    cx,
                );
                assert_eq!(browser.expanded, expanded);
                assert_eq!(browser.root, root);
            });
        });
        cx.run_until_parked();
        assert!(
            browser.read_with(cx, |browser, _| browser.directories[&nested]
                .as_ref()
                .unwrap()
                .iter()
                .any(|entry| entry.path == file))
        );
    }

    #[gpui::test]
    fn explorer_automatically_refreshes_without_resetting_expansion(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let root = tempfile::tempdir().unwrap();
        // Directory entries use checked_path's canonical checkout path. macOS
        // temporary paths may begin at the /var alias for /private/var.
        let root_path = fs_err::canonicalize(root.path()).unwrap();
        let nested = root_path.join("nested");
        fs_err::create_dir(&nested).unwrap();
        let (browser, cx) =
            cx.add_window_view(|window, cx| FileBrowser::new(root_path, window, cx));
        cx.run_until_parked();
        cx.update(|window, cx| {
            window.activate_window();
            browser.update(cx, |browser, cx| {
                browser.toggle_directory(nested.clone(), cx);
                let _ = browser.explorer("Project".into(), "Checkout".into(), false, window, cx);
            });
        });
        cx.run_until_parked();
        let first = nested.join("created.rs");
        let renamed = nested.join("renamed.rs");
        for (before, after) in [
            (None, Some(&first)),
            (Some(&first), Some(&renamed)),
            (Some(&renamed), None),
        ] {
            match (before, after) {
                (None, Some(path)) => fs_err::write(path, "fn main() {}").unwrap(),
                (Some(old), Some(new)) => fs_err::rename(old, new).unwrap(),
                (Some(path), None) => fs_err::remove_file(path).unwrap(),
                _ => unreachable!(),
            }
            cx.executor()
                .advance_clock(std::time::Duration::from_secs(1));
            cx.run_until_parked();
            browser.read_with(cx, |browser, _| {
                assert!(browser.expanded.contains(&nested));
                let entries = browser.directories.get(&nested).unwrap().as_ref().unwrap();
                assert_eq!(
                    entries.iter().map(|entry| &entry.path).collect::<Vec<_>>(),
                    after.into_iter().collect::<Vec<_>>()
                );
            });
        }
    }
    #[gpui::test]
    fn narrow_file_header_keeps_back_path_and_source_inside_viewer(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("long-file-name-for-narrow-review.md");
        let (browser, cx) = cx.add_window_view(|window, cx| {
            let mut browser = FileBrowser::new(root.path().to_owned(), window, cx);
            browser.target = Some(FileTarget {
                path,
                line: None,
                transcript_link: false,
            });
            browser.content = Content::text("# Narrow header".into(), "markdown");
            browser.visible = true;
            browser
        });
        for (width, rem) in [(240., 16.), (240., 20.), (500., 16.)] {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(600.)));
            cx.update(|window, cx| {
                window.set_rem_size(gpui::px(rem));
                browser.update(cx, |_, cx| cx.notify());
                let _ = window.draw(cx);
            });
            let viewer = cx.debug_bounds("file-viewer").unwrap();
            let back = cx.debug_bounds("file-viewer-back").unwrap();
            let path = cx.debug_bounds("file-viewer-path").unwrap();
            let source = cx.debug_bounds("file-viewer-source").unwrap();
            for bounds in [back, path, source] {
                assert!(bounds.left()>=viewer.left() && bounds.right()<=viewer.right(),"header control clipped at width={width} rem={rem}: {bounds:?} outside {viewer:?}");
            }
            assert!(path.size.width > gpui::px(0.));
            assert!((source.center().y - back.center().y).abs() <= gpui::px(0.5));
            assert!((path.center().y - back.center().y).abs() <= gpui::px(0.5));
            assert!(back.right() <= path.left());
            assert!(path.right() <= source.left());
        }
    }
    #[gpui::test]
    fn browser_icon_aligns_with_back_at_narrow_widths_and_zoom(cx: &mut gpui::TestAppContext) {
        cx.update(gpui_component::init);
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("long-file-name-for-narrow-review.html");
        let (browser, cx) = cx.add_window_view(|window, cx| {
            let mut browser = FileBrowser::new(root.path().to_owned(), window, cx);
            browser.target = Some(FileTarget {
                path,
                line: None,
                transcript_link: false,
            });
            browser.content = Content::text("# Narrow header".into(), "html");
            browser.visible = true;
            browser
        });
        for (width, rem) in [(240., 16.), (240., 20.), (500., 16.)] {
            cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(600.)));
            cx.update(|window, cx| {
                window.set_rem_size(gpui::px(rem));
                browser.update(cx, |_, cx| cx.notify());
                let _ = window.draw(cx);
            });
            let viewer = cx.debug_bounds("file-viewer").unwrap();
            let back = cx.debug_bounds("file-viewer-back").unwrap();
            let path = cx.debug_bounds("file-viewer-path").unwrap();
            let source = cx.debug_bounds("file-viewer-browser").unwrap();
            for bounds in [back, path, source] {
                assert!(bounds.left()>=viewer.left() && bounds.right()<=viewer.right(),"header control clipped at width={width} rem={rem}: {bounds:?} outside {viewer:?}");
            }
            assert!(path.size.width > gpui::px(0.));
            assert!((source.center().y - back.center().y).abs() <= gpui::px(0.5));
            assert!((path.center().y - back.center().y).abs() <= gpui::px(0.5));
            assert!(back.right() <= path.left());
            assert!(path.right() <= source.left());
        }
    }
    #[gpui::test]
    fn checkout_changes_discard_inflight_file_and_folder_results(cx: &mut gpui::TestAppContext) {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let file = first.path().join("first.rs");
        fs_err::write(&file, "fn first() {}\n").unwrap();
        cx.update(gpui_component::init);
        let (browser, cx) =
            cx.add_window_view(|window, cx| FileBrowser::new(first.path().to_owned(), window, cx));
        cx.update(|window, cx| {
            browser.update(cx, |browser, cx| {
                browser.open(
                    FileTarget {
                        path: file,
                        line: Some(1),
                        transcript_link: false,
                    },
                    window,
                    cx,
                );
                browser.set_root(second.path().to_owned(), cx);
            });
        });
        cx.run_until_parked();
        browser.read_with(cx, |browser, _| {
            assert!(!browser.visible);
            assert!(browser.target.is_none());
            assert!(browser
                .directories
                .keys()
                .all(|path| path.starts_with(second.path())));
            assert!(browser.pending.is_empty());
        });
    }
    #[cfg(unix)]
    #[test]
    fn nonregular_files_are_rejected_before_opening() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("pipe");
        assert!(std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .unwrap()
            .success());
        assert!(read_content(root.path(), &path, false).is_err());
    }
    #[test]
    fn local_links_decode_and_keep_lines_out_of_paths() {
        let checkout = tempfile::tempdir().unwrap();
        let root = checkout.path();
        let spaced = root.join("a b.rs");
        let file_url = gpui::http_client::Url::from_file_path(&spaced).unwrap();
        for (target, path, line) in [
            (
                "src/main.rs:42".to_owned(),
                root.join("src/main.rs"),
                Some(42),
            ),
            (
                "src/main.rs:42:7".to_owned(),
                root.join("src/main.rs"),
                Some(42),
            ),
            (
                "src/main.rs#L12".to_owned(),
                root.join("src/main.rs"),
                Some(12),
            ),
            (format!("{file_url}#L9"), spaced.clone(), Some(9)),
            (
                format!("sandbox:{}?view=source#L9", file_url.path()),
                spaced.clone(),
                Some(9),
            ),
            (
                format!("{}#L11", spaced.display()),
                spaced.clone(),
                Some(11),
            ),
        ] {
            let result = local_target(&target, root).unwrap();
            assert_eq!(result.path, path);
            assert_eq!(result.line, line);
        }
        for target in [
            "https://example.com/file.rs",
            "mailto:a@b.com",
            "//server/file",
            "sandbox://server/file",
            "sandbox:relative.md",
            "sandbox:/",
        ] {
            assert!(local_target(target, root).is_none());
        }
    }

    #[test]
    fn explicit_transcript_file_reads_do_not_enable_external_directory_browsing() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let path = outside.path().join("output.md");
        fs_err::write(&path, "# Selected file").unwrap();
        assert!(read_content(root.path(), &path, false).is_err());
        assert!(matches!(
            read_content(root.path(), &path, true).unwrap(),
            Content::Text { .. }
        ));
        assert!(read_directory(root.path(), outside.path()).is_err());
        assert!(read_content(root.path(), outside.path(), true).is_err());
    }
    #[test]
    fn reads_reject_escape_binary_and_large_files() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::NamedTempFile::new().unwrap();
        assert!(checked_path(root.path(), outside.path()).is_err());
        let binary = root.path().join("binary");
        fs_err::write(&binary, b"a\0b").unwrap();
        assert!(read_content(root.path(), &binary, false).is_err());
        let large = root.path().join("large.rs");
        let f = fs_err::File::create(&large).unwrap();
        f.set_len(MAX_FILE_BYTES + 1).unwrap();
        assert!(read_content(root.path(), &large, false).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn symlink_escape_is_rejected() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::NamedTempFile::new().unwrap();
        let link = root.path().join("link.rs");
        std::os::unix::fs::symlink(outside.path(), &link).unwrap();
        assert!(read_content(root.path(), &link, false).is_err());
    }
}
