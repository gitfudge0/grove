use std::{
    cell::RefCell,
    collections::HashMap,
    hash::{Hash, Hasher},
    ops::Range,
    rc::Rc,
    sync::{Arc, Mutex},
};

use gpui::{
    AnyElement, App, DefiniteLength, Div, ElementId, FontStyle, FontWeight, Half, HighlightStyle,
    Hsla, InteractiveElement as _, IntoElement, ObjectFit, Overflow, ParentElement, ScrollHandle,
    SharedString, SharedUri, StatefulInteractiveElement, Styled, StyledImage as _, Window, div,
    img, prelude::FluentBuilder as _, px, relative, rems,
};
use markdown::mdast;
use ropey::Rope;

use crate::{
    ActiveTheme as _, Icon, IconName, StyledExt, WindowExt as _, h_flex,
    highlighter::{HighlightTheme, LanguageRegistry, SyntaxHighlighter},
    input::{InputEdit, RopeExt as _},
    scroll::horizontal_scroll_area,
    text::{
        CodeBlockActionsFn, CodeBlockInlineActionsFn, MarkdownExtensions, MarkdownNode,
        document::NodeRenderOptions,
        inline::{CellBounds, Inline, InlineState},
        inline_flow::{InlineFlow, InlineFlowItem},
    },
    tooltip::Tooltip,
    v_flex,
};

use super::{TextViewStyle, utils::list_item_prefix};

thread_local! {
    static CODE_BLOCK_HIGHLIGHTERS: RefCell<HashMap<SharedString, SyntaxHighlighter>> =
        RefCell::new(HashMap::new());
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum BlockNode {
    Root {
        children: Vec<BlockNode>,
        span: Option<Span>,
    },
    Paragraph(Paragraph),
    Heading {
        level: u8,
        children: Paragraph,
        span: Option<Span>,
    },
    Blockquote {
        children: Vec<BlockNode>,
        span: Option<Span>,
    },
    List {
        /// Only ListItem; others are ignored.
        children: Vec<BlockNode>,
        ordered: bool,
        span: Option<Span>,
    },
    ListItem {
        children: Vec<BlockNode>,
        spread: bool,
        /// `None` means it's not a checkbox.
        checked: Option<bool>,
        span: Option<Span>,
    },
    CodeBlock(CodeBlock),
    Custom(MarkdownNode),
    Table(Table),
    Break {
        html: bool,
        span: Option<Span>,
    },
    HorizontalRule {
        span: Option<Span>,
    },
    /// For to_markdown's raw definition.
    Definition {
        identifier: SharedString,
        url: SharedString,
        title: Option<SharedString>,
        span: Option<Span>,
    },
    Unknown,
}

#[derive(Clone, Copy)]
enum BlockTextKind {
    All,
    Selected,
}

impl BlockNode {
    pub(super) fn is_list_item(&self) -> bool {
        matches!(self, Self::ListItem { .. })
    }

    /// Omits empty parent nodes.
    pub(super) fn compact(self) -> BlockNode {
        match self {
            Self::Root { mut children, .. } if children.len() == 1 => children.remove(0).compact(),
            _ => self,
        }
    }

    pub(crate) fn span(&self) -> Option<Span> {
        match self {
            BlockNode::Root { span, .. } => *span,
            BlockNode::Paragraph(paragraph) => paragraph.span,
            BlockNode::Heading { span, .. } => *span,
            BlockNode::Blockquote { span, .. } => *span,
            BlockNode::List { span, .. } => *span,
            BlockNode::ListItem { span, .. } => *span,
            BlockNode::CodeBlock(code_block) => code_block.span,
            BlockNode::Custom(el) => el.span,
            BlockNode::Table(table) => table.span,
            BlockNode::Break { span, .. } => *span,
            BlockNode::HorizontalRule { span, .. } => *span,
            BlockNode::Definition { span, .. } => *span,
            BlockNode::Unknown { .. } => None,
        }
    }

    pub(super) fn text(&self) -> String {
        self.text_by_kind(BlockTextKind::All)
    }

    pub(super) fn selected_text(&self) -> String {
        self.text_by_kind(BlockTextKind::Selected)
    }

    fn text_by_kind(&self, kind: BlockTextKind) -> String {
        let mut text = String::new();
        match self {
            BlockNode::Root { children, .. } => {
                let block_text = Self::children_text(children, kind);
                if !block_text.is_empty() {
                    text.push_str(&block_text);
                    text.push('\n');
                }
            }
            BlockNode::Paragraph(paragraph) => {
                let block_text = match kind {
                    BlockTextKind::All => paragraph.text(),
                    BlockTextKind::Selected => paragraph.selected_text(),
                };
                if !block_text.is_empty() {
                    text.push_str(&block_text);
                    text.push('\n');
                }
            }
            BlockNode::Heading { children, .. } => {
                let block_text = match kind {
                    BlockTextKind::All => children.text(),
                    BlockTextKind::Selected => children.selected_text(),
                };
                if !block_text.is_empty() {
                    text.push_str(&block_text);
                    text.push('\n');
                }
            }
            BlockNode::List { children, .. } | BlockNode::ListItem { children, .. } => {
                text.push_str(&Self::children_text(children, kind));
            }
            BlockNode::Blockquote { children, .. } => {
                let block_text = Self::children_text(children, kind);

                if !block_text.is_empty() {
                    text.push_str(&block_text);
                    text.push('\n');
                }
            }
            BlockNode::Table(table) => {
                for row in &table.children {
                    let mut cells = row.children.iter().filter_map(|cell| match kind {
                        BlockTextKind::All => Some(cell.children.text()),
                        BlockTextKind::Selected => {
                            let value = cell.children.selected_text();
                            (!value.is_empty()).then_some(value)
                        }
                    });
                    // Emit separators only between contributing cells and one
                    // terminator per contributing row, as for a paragraph.
                    if let Some(first) = cells.next() {
                        text.push_str(&first);
                        for cell in cells {
                            text.push('\t');
                            text.push_str(&cell);
                        }
                        text.push('\n');
                    }
                }
            }
            BlockNode::CodeBlock(code_block) => {
                let block_text = match kind {
                    BlockTextKind::All => code_block.text(),
                    BlockTextKind::Selected => code_block.selected_text(),
                };
                if !block_text.is_empty() {
                    text.push_str(&block_text);
                    text.push('\n');
                }
            }
            BlockNode::Custom(node) => {
                if let BlockTextKind::All = kind {
                    let content = node.as_text();
                    if !content.is_empty() {
                        text.push_str(content);
                        text.push('\n');
                    }
                }
            }
            BlockNode::Definition { .. }
            | BlockNode::Break { .. }
            | BlockNode::HorizontalRule { .. }
            | BlockNode::Unknown { .. } => {}
        }

        text
    }

    fn children_text(children: &[BlockNode], kind: BlockTextKind) -> String {
        let mut text = String::new();
        for child in children.iter() {
            text.push_str(&child.text_by_kind(kind));
        }

        text
    }

    /// Mirrors the [`selected_text`](Self::selected_text) traversal, so selection clears without a repaint.
    pub(super) fn clear_selection(&self) {
        match self {
            BlockNode::Root { children, .. }
            | BlockNode::Blockquote { children, .. }
            | BlockNode::List { children, .. }
            | BlockNode::ListItem { children, .. } => {
                for child in children.iter() {
                    child.clear_selection();
                }
            }
            BlockNode::Paragraph(paragraph) => paragraph.clear_selection(),
            BlockNode::Heading { children, .. } => children.clear_selection(),
            BlockNode::Table(table) => {
                for row in table.children.iter() {
                    for cell in row.children.iter() {
                        cell.children.clear_selection();
                    }
                }
            }
            BlockNode::CodeBlock(code_block) => code_block.clear_selection(),
            BlockNode::Custom { .. }
            | BlockNode::Definition { .. }
            | BlockNode::Break { .. }
            | BlockNode::HorizontalRule { .. }
            | BlockNode::Unknown { .. } => {}
        }
    }
}

#[allow(unused)]
#[derive(Debug, Default, Clone, PartialEq)]
pub struct LinkMark {
    pub url: SharedString,
    /// For footnotes.
    pub identifier: Option<SharedString>,
    pub title: Option<SharedString>,
}

impl LinkMark {
    pub(super) fn open(&self, cx: &App) {
        // Markdown artifact links can be absolute filesystem paths. The platform
        // URL opener (NSWorkspace on macOS) requires a file URL, not a bare path.
        // Parse as a URL to encode spaces/Unicode while preserving existing
        // percent escapes and fragments, such as an HTML section or #L42.
        if self.url.starts_with('/') && !self.url.starts_with("//") {
            if let Ok(url) = gpui::http_client::Url::parse(&format!("file://{}", self.url)) {
                cx.open_url(url.as_str());
                return;
            }
        }
        cx.open_url(&self.url);
    }
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct TextMark {
    pub bold: bool,
    pub italic: bool,
    pub strikethrough: bool,
    pub underline: bool,
    pub code: bool,
    /// `<mark>` background color; `None` means not highlighted.
    pub highlight: Option<Hsla>,
    pub link: Option<LinkMark>,
}

impl TextMark {
    pub fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }

    pub fn strikethrough(mut self) -> Self {
        self.strikethrough = true;
        self
    }

    pub fn underline(mut self) -> Self {
        self.underline = true;
        self
    }

    pub fn code(mut self) -> Self {
        self.code = true;
        self
    }

    pub fn highlight(mut self, color: Hsla) -> Self {
        self.highlight = Some(color);
        self
    }

    pub fn link(mut self, link: impl Into<LinkMark>) -> Self {
        self.link = Some(link.into());
        self
    }

    pub fn merge(&mut self, other: TextMark) {
        self.bold |= other.bold;
        self.italic |= other.italic;
        self.strikethrough |= other.strikethrough;
        self.underline |= other.underline;
        self.code |= other.code;
        if other.highlight.is_some() {
            self.highlight = other.highlight;
        }
        if let Some(link) = other.link {
            self.link = Some(link);
        }
    }
}

#[derive(Debug, Default, Copy, Clone, PartialEq)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl From<Span> for ElementId {
    fn from(value: Span) -> Self {
        ElementId::Name(format!("md-{}:{}", value.start, value.end).into())
    }
}

#[allow(unused)]
#[derive(Debug, Default, Clone)]
pub struct ImageNode {
    pub url: SharedUri,
    pub link: Option<LinkMark>,
    pub title: Option<SharedString>,
    pub alt: Option<SharedString>,
    pub width: Option<DefiniteLength>,
    pub height: Option<DefiniteLength>,
}

impl ImageNode {
    pub fn title(&self) -> String {
        self.title
            .clone()
            .unwrap_or_else(|| self.alt.clone().unwrap_or_default())
            .to_string()
    }
}

impl PartialEq for ImageNode {
    fn eq(&self, other: &Self) -> bool {
        self.url == other.url
            && self.link == other.link
            && self.title == other.title
            && self.alt == other.alt
            && self.width == other.width
            && self.height == other.height
    }
}

#[derive(Default, Clone, Debug)]
pub(crate) struct InlineNode {
    pub(crate) text: SharedString,
    pub(crate) image: Option<ImageNode>,
    pub(crate) marks: Vec<(Range<usize>, TextMark)>,

    pub(super) state: Arc<Mutex<InlineState>>,
}

impl PartialEq for InlineNode {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text && self.image == other.image && self.marks == other.marks
    }
}

impl InlineNode {
    pub(crate) fn new(text: impl Into<SharedString>) -> Self {
        Self {
            text: text.into(),
            image: None,
            marks: vec![],
            state: Arc::new(Mutex::new(InlineState::default())),
        }
    }

    pub(crate) fn image(image: ImageNode) -> Self {
        let mut this = Self::new("");
        this.image = Some(image);
        this
    }

    pub(crate) fn marks(mut self, marks: Vec<(Range<usize>, TextMark)>) -> Self {
        self.marks = marks;
        self
    }
}

/// Cloneable (unlike other Elements) since it's used in the Node AST and keeps selection state there.
#[derive(Debug, Clone, Default)]
pub(crate) struct Paragraph {
    pub(super) span: Option<Span>,
    pub(super) children: Vec<InlineNode>,
    /// Reference-link map: identifier -> url.
    pub(super) link_refs: HashMap<SharedString, SharedString>,

    pub(crate) state: Arc<Mutex<InlineState>>,
    pub(super) flow_states: super::inline_flow::FragmentStates,
}

impl PartialEq for Paragraph {
    fn eq(&self, other: &Self) -> bool {
        self.span == other.span
            && self.children == other.children
            && self.link_refs == other.link_refs
    }
}

impl Paragraph {
    pub(crate) fn new(text: String) -> Self {
        Self {
            span: None,
            children: vec![InlineNode::new(&text)],
            link_refs: HashMap::new(),
            state: Arc::new(Mutex::new(InlineState::default())),
            flow_states: Default::default(),
        }
    }

    pub(super) fn selected_text(&self) -> String {
        let mut text = String::new();

        for c in self.children.iter() {
            let Ok(state) = c.state.lock() else {
                continue;
            };
            if let Some(selection) = &state.selection {
                text.push_str(&state.text[selection.start..selection.end]);
            }
        }

        if let Ok(state) = self.state.lock()
            && let Some(selection) = &state.selection
        {
            text.push_str(&state.text[selection.start..selection.end]);
        }

        text
    }

    pub(super) fn text(&self) -> String {
        let mut text = String::new();
        for node in self.children.iter() {
            text.push_str(&node.text);
        }
        text
    }

    /// Mirrors the [`selected_text`](Self::selected_text) traversal.
    pub(super) fn clear_selection(&self) {
        for c in self.children.iter() {
            if let Ok(mut state) = c.state.lock() {
                state.selection = None;
            }
        }

        if let Ok(mut state) = self.state.lock() {
            state.selection = None;
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Table {
    pub(crate) children: Vec<TableRow>,
    pub(crate) column_aligns: Vec<ColumnumnAlign>,
    pub(crate) span: Option<Span>,
}

impl Table {
    pub(crate) fn column_align(&self, index: usize) -> ColumnumnAlign {
        self.column_aligns.get(index).copied().unwrap_or_default()
    }
}

#[derive(Debug, Default, Copy, Clone, PartialEq)]
pub(crate) enum ColumnumnAlign {
    #[default]
    Left,
    Center,
    Right,
}

impl From<mdast::AlignKind> for ColumnumnAlign {
    fn from(value: mdast::AlignKind) -> Self {
        match value {
            mdast::AlignKind::None => ColumnumnAlign::Left,
            mdast::AlignKind::Left => ColumnumnAlign::Left,
            mdast::AlignKind::Center => ColumnumnAlign::Center,
            mdast::AlignKind::Right => ColumnumnAlign::Right,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct TableRow {
    pub children: Vec<TableCell>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct TableCell {
    pub children: Paragraph,
    pub width: Option<DefiniteLength>,
}

impl Paragraph {
    pub(crate) fn take(&mut self) -> Paragraph {
        std::mem::replace(
            self,
            Paragraph {
                span: None,
                children: vec![],
                link_refs: Default::default(),
                state: Arc::new(Mutex::new(InlineState::default())),
                flow_states: Default::default(),
            },
        )
    }

    pub(crate) fn is_image(&self) -> bool {
        false
    }

    pub(crate) fn set_span(&mut self, span: Span) {
        self.span = Some(span);
    }

    pub(crate) fn push_str(&mut self, text: &str) {
        self.children.push(
            InlineNode::new(text.to_string()).marks(vec![(0..text.len(), TextMark::default())]),
        );
    }

    pub(crate) fn push(&mut self, text: InlineNode) {
        self.children.push(text);
    }

    pub(crate) fn push_image(&mut self, image: ImageNode) {
        self.children.push(InlineNode::image(image));
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.children.is_empty()
            || self
                .children
                .iter()
                .all(|node| node.text.is_empty() && node.image.is_none())
    }

    pub(crate) fn text_len(&self) -> usize {
        self.children
            .iter()
            .map(|node| node.text.len())
            .sum::<usize>()
    }

    pub(crate) fn merge(&mut self, other: Self) {
        self.children.extend(other.children);
    }
}

#[derive(Debug, Clone)]
struct CachedCodeBlockStyles {
    /// The theme used to compute `styles`.
    highlight_theme: Arc<HighlightTheme>,
    styles: Arc<[(Range<usize>, HighlightStyle)]>,
}

#[derive(Debug, Clone)]
pub struct CodeBlock {
    lang: Option<SharedString>,
    highlighting_enabled: bool,
    closed_fence: bool,
    content_digest: u64,
    styles: Arc<Mutex<Option<CachedCodeBlockStyles>>>,
    state: Arc<Mutex<InlineState>>,
    pub span: Option<Span>,
}

impl PartialEq for CodeBlock {
    fn eq(&self, other: &Self) -> bool {
        self.lang == other.lang
            && self.closed_fence == other.closed_fence
            && self.highlighting_enabled == other.highlighting_enabled
            && self.code() == other.code()
            && self.span == other.span
    }
}

impl CodeBlock {
    pub fn lang(&self) -> Option<SharedString> {
        self.lang.clone()
    }

    pub(super) fn render_state_key(&self) -> usize {
        Arc::as_ptr(&self.state) as usize
    }

    pub(super) fn release_cached_layout(&self) {
        super::inline::release_cached_layout(&self.state);
    }

    /// Content identity computed once when this immutable block is parsed.
    pub fn content_digest(&self) -> u64 {
        self.content_digest
    }

    pub fn code(&self) -> SharedString {
        self.state
            .lock()
            .map(|state| state.text.clone())
            .unwrap_or_default()
    }

    pub(crate) fn new(
        code: SharedString,
        lang: Option<SharedString>,
        span: Option<impl Into<Span>>,
    ) -> Self {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        code.as_str().hash(&mut hasher);
        let content_digest = hasher.finish();
        let state = Arc::new(Mutex::new(InlineState::default()));
        if let Ok(mut state) = state.lock() {
            state.set_text(code);
        }

        Self {
            lang,
            content_digest,
            highlighting_enabled: true,
            closed_fence: false,
            styles: Arc::new(Mutex::new(None)),
            state,
            span: span.map(|s| s.into()),
        }
    }

    /// True only for an explicitly closed Markdown fence, computed while parsing.
    pub fn is_closed_fence(&self) -> bool {
        self.closed_fence
    }

    pub(crate) fn closed_fence(mut self, closed: bool) -> Self {
        self.closed_fence = closed;
        self
    }

    pub(crate) fn defer_highlighting(mut self, defer: bool) -> Self {
        self.highlighting_enabled = !defer;
        self
    }

    pub(crate) fn styles(
        &self,
        highlight_theme: &Arc<HighlightTheme>,
    ) -> Arc<[(Range<usize>, HighlightStyle)]> {
        if !self.highlighting_enabled {
            return Arc::from([]);
        }
        let Some(lang) = &self.lang else {
            return Arc::from([]);
        };

        let Ok(mut styles) = self.styles.lock() else {
            return Arc::from([]);
        };

        // Pointer identity is the fast path; a reallocated-but-equivalent theme adopts its Arc so later renders also hit it.
        if let Some(cached) = styles.as_mut() {
            if Arc::ptr_eq(&cached.highlight_theme, highlight_theme) {
                return cached.styles.clone();
            }

            if cached.highlight_theme.as_ref() == highlight_theme.as_ref() {
                cached.highlight_theme = highlight_theme.clone();
                return cached.styles.clone();
            }
        }

        let code = self.code();
        let computed_styles: Arc<[_]> = CODE_BLOCK_HIGHLIGHTERS
            .with(|cache| {
                let mut cache = cache.borrow_mut();
                let highlighter = cache
                    .entry(lang.clone())
                    .or_insert_with(|| SyntaxHighlighter::new(lang));

                if let Some(config) = LanguageRegistry::singleton().language(lang)
                    && highlighter.language() != &config.name
                {
                    *highlighter = SyntaxHighlighter::new(lang);
                }

                let old_end_byte = highlighter.text().len();
                let old_end_position = highlighter.text().offset_to_point(old_end_byte);
                let code_rope = Rope::from_str(code.as_str());

                let prefix = highlighter
                    .text()
                    .bytes()
                    .zip(code.bytes())
                    .take_while(|(a, b)| a == b)
                    .count();
                // Never split a UTF-8 scalar when the changed suffix starts inside it.
                let mut prefix = prefix;
                while !code.is_char_boundary(prefix) {
                    prefix -= 1;
                }
                let start_position = highlighter.text().offset_to_point(prefix);
                let edit = InputEdit {
                    start_byte: prefix,
                    old_end_byte,
                    new_end_byte: code.len(),
                    start_position,
                    old_end_position,
                    new_end_position: code_rope.offset_to_point(code.len()),
                };

                highlighter.update(Some(edit), &code_rope, None);
                highlighter.styles(&(0..code.len()), highlight_theme)
            })
            .into();
        *styles = Some(CachedCodeBlockStyles {
            highlight_theme: highlight_theme.clone(),
            styles: computed_styles.clone(),
        });
        computed_styles
    }

    pub(super) fn selected_text(&self) -> String {
        let mut text = String::new();
        if let Ok(state) = self.state.lock()
            && let Some(selection) = &state.selection
        {
            text.push_str(&state.text[selection.start..selection.end]);
        }
        text
    }

    pub(super) fn text(&self) -> String {
        self.state
            .lock()
            .map(|state| state.text.to_string())
            .unwrap_or_default()
    }

    pub(super) fn clear_selection(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.selection = None;
        }
    }

    fn render(
        &self,
        options: &NodeRenderOptions,
        node_cx: &NodeContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let style = &node_cx.style;
        let source = Inline::new(
            "code",
            self.state.clone(),
            vec![],
            self.styles(&cx.theme().highlight_theme),
        )
        .cache_layout();
        let inline_actions = node_cx
            .code_block_inline_actions
            .as_ref()
            .and_then(|actions| actions(self, window, cx));
        let compact = inline_actions.is_some();
        let font = cx.theme().font_family.clone();

        let source_row = |source: Inline, action: AnyElement| {
            div()
                .flex()
                .items_start()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .debug_selector(|| "inline-code-source".into())
                        .child(source),
                )
                .child(
                    div()
                        .flex_shrink_0()
                        .font_family(font.clone())
                        .child(action),
                )
        };

        div()
            .w_full()
            .min_w_0()
            .when(!options.is_last, |this| this.pb(style.paragraph_gap))
            .child(
                div()
                    .id(("codeblock", options.ix))
                    .w_full()
                    .min_w_0()
                    .p_3()
                    .rounded(cx.theme().radius)
                    .bg(cx.theme().tokens.muted)
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(cx.theme().mono_font_size)
                    .relative()
                    .refine_style(&style.code_block)
                    .when(compact, |this| this.p_2().pt_1())
                    .map(|this| {
                        if let Some((metadata, action)) = inline_actions {
                            this.child(
                                div()
                                    .flex()
                                    .mb_2()
                                    .font_family(font.clone())
                                    .child(metadata),
                            )
                            .child(source_row(source, action))
                        } else if let Some(actions) = &node_cx.code_block_actions {
                            let actions = actions(self, window, cx);
                            if node_cx.code_block_footer.is_some() {
                                this.child(source_row(source, actions))
                            } else {
                                this.child(source).child(
                                    div()
                                        .id("actions")
                                        .absolute()
                                        .top_2()
                                        .right_2()
                                        .bg(cx.theme().tokens.muted)
                                        .rounded(cx.theme().radius)
                                        .child(actions),
                                )
                            }
                        } else {
                            this.child(source)
                        }
                    })
                    .when_some(node_cx.code_block_footer.clone(), |this, footer| {
                        this.child(
                            div()
                                .font_family(cx.theme().font_family.clone())
                                .child(footer(self, window, cx)),
                        )
                    }),
            )
            .into_any_element()
    }
}

#[derive(Default, Clone)]
pub(crate) struct NodeContext {
    /// Byte offset in the original markdown text, for incremental updates.
    pub(crate) offset: usize,
    pub(crate) link_refs: HashMap<SharedString, LinkMark>,
    pub(crate) style: TextViewStyle,
    pub(crate) code_block_actions: Option<Arc<CodeBlockActionsFn>>,
    pub(crate) code_block_inline_actions: Option<Arc<CodeBlockInlineActionsFn>>,
    pub(crate) code_block_footer: Option<Arc<CodeBlockActionsFn>>,
    pub(crate) markdown_extensions: Arc<MarkdownExtensions>,
}

impl NodeContext {
    pub(super) fn add_ref(&mut self, identifier: SharedString, link: LinkMark) {
        self.link_refs.insert(identifier, link);
    }
}

impl PartialEq for NodeContext {
    fn eq(&self, other: &Self) -> bool {
        self.link_refs == other.link_refs && self.style == other.style
        // code_block_actions/markdown_extensions intentionally not compared: closures can't be.
    }
}

impl Paragraph {
    fn render(
        &self,
        cell: Option<CellBounds>,
        node_cx: &NodeContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let span = self.span;
        let children = &self.children;

        let custom_link = children.iter().any(|child| {
            child.marks.iter().any(|(_, mark)| {
                mark.link
                    .as_ref()
                    .is_some_and(|link| node_cx.markdown_extensions.may_render_link(&link.url))
            })
        });
        if self.should_render_inline_flow() || custom_link {
            let (mut items, footer) = InlineFlow::render_links(
                span.unwrap_or_default().start,
                self.inline_flow_items(node_cx, cx),
                &node_cx.markdown_extensions,
                window,
                cx,
            );
            // A standalone app-owned link is a native paragraph child, so its
            // labels and action group can wrap to the actual parent width.
            // Measuring it as an atomic inline image uses intrinsic width and
            // lets long labels overflow narrow transcript panes.
            let content = if items.len() == 1
                && let InlineFlowItem::Custom { element } = &mut items[0]
            {
                element.take()
            } else if self.should_render_inline_flow()
                || items
                    .iter()
                    .any(|item| matches!(item, InlineFlowItem::Custom { .. }))
            {
                Some(
                    InlineFlow::new(
                        span.unwrap_or_default(),
                        items,
                        self.flow_states.clone(),
                        self.state.clone(),
                        cell.clone(),
                    )
                    .into_any_element(),
                )
            } else {
                None
            };
            if let Some(content) = content {
                return if let Some(footer) = footer {
                    v_flex()
                        .min_w_0()
                        .child(content)
                        .child(footer)
                        .into_any_element()
                } else {
                    content
                };
            }
        }

        let mut child_nodes: Vec<AnyElement> = vec![];

        let mut text = String::new();
        let mut highlights: Vec<(Range<usize>, HighlightStyle)> = vec![];
        let mut links: Vec<(Range<usize>, LinkMark)> = vec![];
        let mut offset = 0;

        let mut ix = 0;
        for inline_node in children {
            let text_len = inline_node.text.len();
            text.push_str(&inline_node.text);

            if let Some(image) = &inline_node.image {
                if text.len() > 0 {
                    if let Ok(mut state) = inline_node.state.lock() {
                        state.set_text(text.clone().into());
                    }
                    child_nodes.push(
                        Inline::new(
                            ix,
                            inline_node.state.clone(),
                            links.clone(),
                            highlights.clone(),
                        )
                        .in_cell(cell.clone())
                        .into_any_element(),
                    );
                }
                child_nodes.push(
                    img(image.url.clone())
                        .id(ix)
                        .object_fit(ObjectFit::Contain)
                        .max_w(relative(1.))
                        .when_some(image.width, |this, width| this.w(width))
                        .when_some(image.link.clone(), |this, link| {
                            let title = image.title();
                            this.cursor_pointer()
                                .tooltip(move |window, cx| {
                                    Tooltip::new(title.clone()).build(window, cx)
                                })
                                .on_click(move |_, window, cx| {
                                    window.end_text_selection(cx);
                                    cx.stop_propagation();
                                    link.open(cx);
                                })
                        })
                        .into_any_element(),
                );

                text.clear();
                links.clear();
                highlights.clear();
                offset = 0;
            } else {
                let mut node_highlights = vec![];
                for (range, style) in &inline_node.marks {
                    let inner_range = (offset + range.start)..(offset + range.end);

                    let mut highlight = HighlightStyle::default();
                    if style.bold {
                        highlight.font_weight = Some(FontWeight::BOLD);
                    }
                    if style.italic {
                        highlight.font_style = Some(FontStyle::Italic);
                    }
                    if style.strikethrough {
                        highlight.strikethrough = Some(gpui::StrikethroughStyle {
                            thickness: gpui::px(1.),
                            ..Default::default()
                        });
                    }
                    if style.underline {
                        highlight.underline = Some(gpui::UnderlineStyle {
                            thickness: gpui::px(1.),
                            ..Default::default()
                        });
                    }
                    if style.code {
                        highlight.background_color = Some(cx.theme().accent);
                        highlight.font_weight = Some(FontWeight::MEDIUM);
                    }
                    if let Some(color) = style.highlight {
                        highlight.background_color = Some(color);
                    }

                    if let Some(mut link_mark) = style.link.clone() {
                        highlight.color = Some(cx.theme().muted_foreground);
                        highlight.underline = Some(gpui::UnderlineStyle {
                            thickness: gpui::px(1.),
                            ..Default::default()
                        });

                        if let Some(identifier) = link_mark.identifier.as_ref() {
                            if let Some(mark) = node_cx.link_refs.get(identifier) {
                                link_mark = mark.clone();
                            }
                        }

                        links.push((inner_range.clone(), link_mark));
                    }

                    node_highlights.push((inner_range, highlight));
                }

                highlights = gpui::combine_highlights(highlights, node_highlights).collect();
                offset += text_len;
            }
            ix += 1;
        }

        if text.len() > 0 {
            if let Ok(mut state) = self.state.lock() {
                state.set_text(text.into());
            }
            child_nodes.push(
                Inline::new(ix, self.state.clone(), links, highlights)
                    .in_cell(cell)
                    .into_any_element(),
            );
        }

        div()
            .id(span.unwrap_or_default())
            .children(child_nodes)
            .into_any_element()
    }

    fn should_render_inline_flow(&self) -> bool {
        let has_image = self.children.iter().any(|child| child.image.is_some());
        let has_text = self.children.iter().any(|child| !child.text.is_empty());
        has_image && has_text
    }

    fn inline_flow_items(&self, node_cx: &NodeContext, cx: &mut App) -> Vec<InlineFlowItem> {
        let mut items = Vec::new();
        let mut text = String::new();
        let mut highlights: Vec<(Range<usize>, HighlightStyle)> = vec![];
        let mut links: Vec<(Range<usize>, LinkMark)> = vec![];
        let mut offset = 0;

        for inline_node in &self.children {
            let text_len = inline_node.text.len();
            text.push_str(&inline_node.text);

            if let Some(image) = &inline_node.image {
                if !text.is_empty() {
                    if let Ok(mut state) = inline_node.state.lock() {
                        state.set_text(text.clone().into());
                    }
                    items.push(InlineFlowItem::Text {
                        state: inline_node.state.clone(),
                        text: text.clone().into(),
                        links: links.clone(),
                        highlights: highlights.clone(),
                    });
                }

                items.push(InlineFlowItem::Image {
                    url: image.url.clone(),
                    link: image.link.clone(),
                    title: image.title(),
                    width: image.width,
                    height: image.height,
                });

                text.clear();
                links.clear();
                highlights.clear();
                offset = 0;
            } else {
                let mut node_highlights = vec![];
                for (range, style) in &inline_node.marks {
                    let inner_range = (offset + range.start)..(offset + range.end);

                    let mut highlight = HighlightStyle::default();
                    if style.bold {
                        highlight.font_weight = Some(FontWeight::BOLD);
                    }
                    if style.italic {
                        highlight.font_style = Some(FontStyle::Italic);
                    }
                    if style.strikethrough {
                        highlight.strikethrough = Some(gpui::StrikethroughStyle {
                            thickness: gpui::px(1.),
                            ..Default::default()
                        });
                    }
                    if style.underline {
                        highlight.underline = Some(gpui::UnderlineStyle {
                            thickness: gpui::px(1.),
                            ..Default::default()
                        });
                    }
                    if style.code {
                        highlight.background_color = Some(cx.theme().accent);
                        highlight.font_weight = Some(FontWeight::MEDIUM);
                    }
                    if let Some(color) = style.highlight {
                        highlight.background_color = Some(color);
                    }

                    if let Some(mut link_mark) = style.link.clone() {
                        highlight.color = Some(cx.theme().muted_foreground);
                        highlight.underline = Some(gpui::UnderlineStyle {
                            thickness: gpui::px(1.),
                            ..Default::default()
                        });

                        if let Some(identifier) = link_mark.identifier.as_ref()
                            && let Some(mark) = node_cx.link_refs.get(identifier)
                        {
                            link_mark = mark.clone();
                        }

                        links.push((inner_range.clone(), link_mark));
                    }

                    node_highlights.push((inner_range, highlight));
                }

                highlights = gpui::combine_highlights(highlights, node_highlights).collect();
                offset += text_len;
            }
        }

        if !text.is_empty() {
            if let Ok(mut state) = self.state.lock() {
                state.set_text(text.clone().into());
            }
            items.push(InlineFlowItem::Text {
                state: self.state.clone(),
                text: text.into(),
                links,
                highlights,
            });
        }

        items
    }
}

impl Paragraph {
    fn to_markdown(&self) -> String {
        let mut text = self
            .children
            .iter()
            .map(|text_node| {
                let mut text = text_node.text.to_string();
                for (range, style) in &text_node.marks {
                    if style.bold {
                        text = format!("**{}**", &text_node.text[range.clone()]);
                    }
                    if style.italic {
                        text = format!("*{}*", &text_node.text[range.clone()]);
                    }
                    if style.strikethrough {
                        text = format!("~~{}~~", &text_node.text[range.clone()]);
                    }
                    if style.code {
                        text = format!("`{}`", &text_node.text[range.clone()]);
                    }
                    if style.highlight.is_some() {
                        text = format!("=={}==", &text_node.text[range.clone()]);
                    }
                    if let Some(link) = &style.link {
                        text = format!("[{}]({})", &text_node.text[range.clone()], link.url);
                    }
                }

                if let Some(image) = &text_node.image {
                    let alt = image.alt.clone().unwrap_or_default();
                    let title = image
                        .title
                        .clone()
                        .map_or(String::new(), |t| format!(" \"{}\"", t));
                    text.push_str(&format!("![{}]({}{})", alt, image.url, title))
                }

                text
            })
            .collect::<Vec<_>>()
            .join("");

        text.push_str("\n\n");
        text
    }
}

impl BlockNode {
    /// Used to generate markdown for tests.
    #[allow(dead_code)]
    pub(crate) fn to_markdown(&self) -> String {
        match self {
            BlockNode::Root { children, .. } => children
                .iter()
                .map(|child| child.to_markdown())
                .collect::<Vec<_>>()
                .join("\n\n"),
            BlockNode::Paragraph(paragraph) => paragraph.to_markdown(),
            BlockNode::Heading {
                level, children, ..
            } => {
                let hashes = "#".repeat(*level as usize);
                format!("{} {}", hashes, children.to_markdown())
            }
            BlockNode::Blockquote { children, .. } => {
                let content = children
                    .iter()
                    .map(|child| child.to_markdown())
                    .collect::<Vec<_>>()
                    .join("\n\n");

                content
                    .lines()
                    .map(|line| format!("> {}", line))
                    .collect::<Vec<_>>()
                    .join("\n")
            }
            BlockNode::List {
                children, ordered, ..
            } => children
                .iter()
                .enumerate()
                .map(|(i, child)| {
                    let prefix = if *ordered {
                        format!("{}. ", i + 1)
                    } else {
                        "- ".to_string()
                    };
                    format!("{}{}", prefix, child.to_markdown())
                })
                .collect::<Vec<_>>()
                .join("\n"),
            BlockNode::ListItem {
                children, checked, ..
            } => {
                let checkbox = if let Some(checked) = checked {
                    if *checked { "[x] " } else { "[ ] " }
                } else {
                    ""
                };
                format!(
                    "{}{}",
                    checkbox,
                    children
                        .iter()
                        .map(|child| child.to_markdown())
                        .collect::<Vec<_>>()
                        .join("\n")
                )
            }
            BlockNode::CodeBlock(code_block) => {
                format!(
                    "```{}\n{}\n```",
                    code_block.lang.clone().unwrap_or_default(),
                    code_block.code()
                )
            }
            BlockNode::Table(table) => {
                let header = table
                    .children
                    .first()
                    .map(|row| {
                        row.children
                            .iter()
                            .map(|cell| cell.children.to_markdown())
                            .collect::<Vec<_>>()
                            .join(" | ")
                    })
                    .unwrap_or_default();
                let alignments = table
                    .column_aligns
                    .iter()
                    .map(|align| {
                        match align {
                            ColumnumnAlign::Left => ":--",
                            ColumnumnAlign::Center => ":-:",
                            ColumnumnAlign::Right => "--:",
                        }
                        .to_string()
                    })
                    .collect::<Vec<_>>()
                    .join(" | ");
                let rows = table
                    .children
                    .iter()
                    .skip(1)
                    .map(|row| {
                        row.children
                            .iter()
                            .map(|cell| cell.children.to_markdown())
                            .collect::<Vec<_>>()
                            .join(" | ")
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                format!("{}\n{}\n{}", header, alignments, rows)
            }
            BlockNode::Break { html, .. } => {
                if *html {
                    "<br>".to_string()
                } else {
                    "\n".to_string()
                }
            }
            BlockNode::HorizontalRule { .. } => "---".to_string(),
            BlockNode::Custom(node) => node.to_markdown(),
            BlockNode::Definition {
                identifier,
                url,
                title,
                ..
            } => {
                if let Some(title) = title {
                    format!("[{}]: {} \"{}\"", identifier, url, title)
                } else {
                    format!("[{}]: {}", identifier, url)
                }
            }
            BlockNode::Unknown { .. } => "".to_string(),
        }
        .trim()
        .to_string()
    }
}

impl BlockNode {
    fn render_list_item_row(
        content: AnyElement,
        ix: usize,
        options: NodeRenderOptions,
        checked: Option<bool>,
        cx: &mut App,
    ) -> Div {
        h_flex()
            .w_full()
            .flex_1()
            .min_w_0()
            .relative()
            .items_start()
            .content_start()
            .when(!options.todo && checked.is_none(), |this| {
                this.child(list_item_prefix(ix, options.ordered, options.depth))
            })
            .when_some(checked, |this, checked| {
                this.child(
                    div()
                        .flex()
                        .mt(rems(0.4))
                        .mr_1p5()
                        .size(rems(0.875))
                        .items_center()
                        .justify_center()
                        .rounded(cx.theme().radius.half())
                        .border_1()
                        .border_color(cx.theme().primary)
                        .text_color(cx.theme().primary_foreground)
                        .when(checked, |this| {
                            this.bg(cx.theme().tokens.primary)
                                .child(Icon::new(IconName::Check).size_2().text_xs())
                        }),
                )
            })
            .child(div().flex_1().min_w_0().overflow_hidden().child(content))
    }

    fn render_list_item(
        item: &BlockNode,
        ix: usize,
        options: NodeRenderOptions,
        node_cx: &NodeContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        match item {
            BlockNode::ListItem {
                children,
                spread,
                checked,
                ..
            } => v_flex()
                .id(("li", options.ix))
                .w_full()
                .min_w_0()
                .when(*spread, |this| this.child(div()))
                .children({
                    let mut items: Vec<Div> = Vec::with_capacity(children.len());

                    for (child_ix, child) in children.iter().enumerate() {
                        match child {
                            BlockNode::Paragraph { .. } => {
                                let last_not_list = child_ix > 0
                                    && !matches!(children[child_ix - 1], BlockNode::List { .. });

                                let text = child.render_block(
                                    NodeRenderOptions {
                                        depth: options.depth + 1,
                                        todo: checked.is_some(),
                                        is_last: true,
                                        ..options
                                    },
                                    node_cx,
                                    window,
                                    cx,
                                );

                                // Continuation paragraph: stack below the previous row, indented past the bullet/number prefix.
                                if last_not_list {
                                    if let Some(preceding_row) = items.pop() {
                                        items.push(
                                            v_flex().child(preceding_row).child(
                                                div()
                                                    .w_full()
                                                    .pl(rems(1.))
                                                    .overflow_hidden()
                                                    .child(text),
                                            ),
                                        );
                                        continue;
                                    }
                                }

                                items.push(Self::render_list_item_row(
                                    text, ix, options, *checked, cx,
                                ));
                            }
                            BlockNode::List { .. } => {
                                items.push(div().ml(rems(1.)).child(child.render_block(
                                    NodeRenderOptions {
                                        depth: options.depth + 1,
                                        todo: checked.is_some(),
                                        is_last: true,
                                        ..options
                                    },
                                    node_cx,
                                    window,
                                    cx,
                                )));
                            }
                            BlockNode::Root { .. }
                            | BlockNode::Heading { .. }
                            | BlockNode::Blockquote { .. }
                            | BlockNode::CodeBlock(_)
                            | BlockNode::Custom(_)
                            | BlockNode::Table(_)
                            | BlockNode::HorizontalRule { .. } => {
                                let block = child.render_block(
                                    NodeRenderOptions {
                                        depth: options.depth + 1,
                                        todo: checked.is_some(),
                                        is_last: true,
                                        ..options
                                    },
                                    node_cx,
                                    window,
                                    cx,
                                );

                                if child_ix == 0 {
                                    items.push(Self::render_list_item_row(
                                        block, ix, options, *checked, cx,
                                    ));
                                } else {
                                    // Indent to align with a nested sub-list and continuation paragraphs.
                                    items.push(
                                        div()
                                            .w_full()
                                            .min_w_0()
                                            .pl(rems(1.))
                                            .map(|row| {
                                                if matches!(child, BlockNode::CodeBlock(_)) {
                                                    // Allow a live code footer to grow with its list item.
                                                    row.flex_shrink_0()
                                                } else {
                                                    row.overflow_hidden()
                                                }
                                            })
                                            .child(block),
                                    );
                                }
                            }
                            BlockNode::ListItem { .. }
                            | BlockNode::Break { .. }
                            | BlockNode::Definition { .. }
                            | BlockNode::Unknown => {}
                        }
                    }
                    items
                })
                .into_any_element(),
            _ => div().into_any_element(),
        }
    }

    /// Dispatches to horizontally scrollable layout when `style.table` opts into overflow-x: scroll; otherwise wraps to fit the container.
    fn render_table(
        item: &BlockNode,
        options: &NodeRenderOptions,
        node_cx: &NodeContext,
        window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement {
        const DEFAULT_LENGTH: usize = 5;

        let table = match item {
            BlockNode::Table(table) => table,
            _ => return div().into_any_element(),
        };

        // Per-column max text length, used to proportion columns in the wrap layout.
        let mut col_lens: Vec<usize> = vec![];
        for row in table.children.iter() {
            for (ix, cell) in row.children.iter().enumerate() {
                if col_lens.len() <= ix {
                    col_lens.push(DEFAULT_LENGTH);
                }
                col_lens[ix] = col_lens[ix].max(cell.children.text_len());
            }
        }

        if matches!(node_cx.style.table.overflow.x, Some(Overflow::Scroll)) {
            Self::render_scroll_table(table, col_lens.len(), options, node_cx, window, cx)
        } else {
            Self::render_wrap_table(table, &col_lens, options, node_cx, window, cx)
        }
    }

    /// Column widths come from measured shaped text (the widest per column), not char-count heuristics, since fonts are proportional.
    fn render_scroll_table(
        table: &Table,
        col_count: usize,
        options: &NodeRenderOptions,
        node_cx: &NodeContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        const CELL_PAD_PX: f32 = 16.0; // px_2 horizontal padding
        const CELL_MIN_PX: f32 = 48.0;
        const CELL_MAX_PX: f32 = 480.0;

        let text_style = window.text_style();
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        let mut col_w = vec![CELL_MIN_PX; col_count];
        for row in table.children.iter() {
            for (ix, cell) in row.children.iter().enumerate() {
                let Some(slot) = col_w.get_mut(ix) else {
                    continue;
                };
                let mut w = 0.0_f32;
                for line in cell.children.text().split('\n') {
                    let line = line.trim();
                    if line.is_empty() {
                        continue;
                    }
                    let run = text_style.to_run(line.len());
                    let line_w = window
                        .text_system()
                        .layout_line(line, font_size, &[run], None)
                        .width;
                    w = w.max(f32::from(line_w));
                }
                *slot = slot.max((w + CELL_PAD_PX).min(CELL_MAX_PX));
            }
        }
        let total_w: f32 = col_w.iter().sum();

        let style = &node_cx.style;
        let table_scroll_key = if let Some(span) = table.span {
            SharedString::from(format!(
                "{}-table-scroll-{}:{}",
                window.current_view(),
                span.start,
                span.end
            ))
        } else {
            SharedString::from(format!(
                "{}-table-scroll-{}",
                window.current_view(),
                options.ix
            ))
        };
        let scroll_handle = window
            .use_keyed_state(table_scroll_key, cx, |_, _| ScrollHandle::default())
            .read(cx)
            .clone();
        let row_count = table.children.len();
        let mut rows = Vec::with_capacity(row_count);
        for (row_ix, row) in table.children.iter().enumerate() {
            let mut cells = Vec::with_capacity(row.children.len());
            let bounds = Rc::new(RefCell::new(Vec::new()));
            for (ix, cell) in row.children.iter().enumerate() {
                let align = table.column_align(ix);
                let is_last_col = ix == row.children.len() - 1;
                let width = col_w.get(ix).copied().unwrap_or(CELL_MIN_PX);
                cells.push(
                    div()
                        .id(("cell", ix))
                        // flex_grow fills a narrow table; flex_shrink_0 stops columns collapsing when wider than the viewport.
                        .flex_basis(px(width))
                        .flex_grow(width)
                        .flex_shrink_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .when(align == ColumnumnAlign::Center, |this| this.text_center())
                        .when(align == ColumnumnAlign::Right, |this| this.text_right())
                        .px_2()
                        .py_1()
                        .when(!is_last_col, |this| {
                            this.border_r_1().border_color(cx.theme().border)
                        })
                        .refine_style(&style.table_cell)
                        .child(cell.children.render(
                            Some(CellBounds {
                                row: bounds.clone(),
                                column: ix,
                            }),
                            node_cx,
                            window,
                            cx,
                        )),
                );
            }
            rows.push(
                div()
                    .on_children_prepainted(move |cells, _, _| *bounds.borrow_mut() = cells)
                    .id("row")
                    .w_full()
                    .when(row_ix < row_count - 1, |this| this.border_b_1())
                    .border_color(cx.theme().border)
                    .flex()
                    .flex_row()
                    .children(cells),
            );
        }

        div()
            .pb(rems(1.))
            .w_full()
            .child(
                // No border here: ScrollableMask handles overflow-x while vertical wheel events bubble to the parent TextView; the frame is on the inner track.
                horizontal_scroll_area(
                    ("table", options.ix),
                    &scroll_handle,
                    &style.table,
                    // min_w_full fills the frame when narrow; w(total_w) lets it exceed the viewport and scroll when wide.
                    div()
                        .min_w_full()
                        .w(px(total_w))
                        .border_1()
                        .border_color(cx.theme().border)
                        .rounded(cx.theme().radius)
                        .children(rows),
                ),
            )
            .into_any_element()
    }

    /// Columns wrap in proportion to content length; excess minimum widths scroll.
    fn render_wrap_table(
        table: &Table,
        col_lens: &[usize],
        options: &NodeRenderOptions,
        node_cx: &NodeContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        const MAX_LENGTH: usize = 150;
        const CELL_MIN_REM: f32 = 4.;

        let style = &node_cx.style;
        let row_count = table.children.len();
        let table_ix = options.ix;
        // Retain each table’s horizontal position across ordinary redraws.
        let scroll_key = table.span.map_or_else(
            || format!("{}-table-wrap-scroll-{table_ix}", window.current_view()),
            |span| {
                format!(
                    "{}-table-wrap-scroll-{}:{}",
                    window.current_view(),
                    span.start,
                    span.end
                )
            },
        );
        let scroll_handle = window
            .use_keyed_state(SharedString::from(scroll_key), cx, |_, _| {
                ScrollHandle::default()
            })
            .read(cx)
            .clone();
        // Include the track's two hairline borders so the last cell fits completely.
        let minimum_width =
            rems(col_lens.len() as f32 * CELL_MIN_REM).to_pixels(window.rem_size()) + px(2.);
        let mut rows = Vec::with_capacity(row_count);
        for (row_ix, row) in table.children.iter().enumerate() {
            let mut cells = Vec::with_capacity(row.children.len());
            let bounds = Rc::new(RefCell::new(Vec::new()));
            for (ix, cell) in row.children.iter().enumerate() {
                let align = table.column_align(ix);
                let is_last_col = ix == row.children.len() - 1;
                let len = col_lens
                    .get(ix)
                    .copied()
                    .unwrap_or(MAX_LENGTH)
                    .min(MAX_LENGTH);

                cells.push(
                    div()
                        .id(("cell", ix))
                        .debug_selector(move || {
                            format!("markdown-table-{table_ix}-cell-{row_ix}-{ix}")
                        })
                        .overflow_hidden()
                        .when(align == ColumnumnAlign::Center, |this| this.text_center())
                        .when(align == ColumnumnAlign::Right, |this| this.text_right())
                        .min_w(rems(CELL_MIN_REM))
                        .flex_basis(px(0.))
                        .flex_grow(len as f32)
                        .px_2()
                        .py_1()
                        .when(!is_last_col, |this| {
                            this.border_r_1().border_color(cx.theme().border)
                        })
                        .refine_style(&style.table_cell)
                        .child(cell.children.render(
                            Some(CellBounds {
                                row: bounds.clone(),
                                column: ix,
                            }),
                            node_cx,
                            window,
                            cx,
                        )),
                );
            }

            rows.push(
                div()
                    .on_children_prepainted(move |cells, _, _| *bounds.borrow_mut() = cells)
                    .id("row")
                    .w_full()
                    .when(row_ix < row_count - 1, |this| this.border_b_1())
                    .border_color(cx.theme().border)
                    .flex()
                    .flex_row()
                    .children(cells),
            );
        }

        div()
            .pb(rems(1.))
            .w_full()
            .child(horizontal_scroll_area(
                ("table", options.ix),
                &scroll_handle,
                &style.table,
                div()
                    .w_full()
                    .min_w(minimum_width)
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded(cx.theme().radius)
                    .overflow_hidden()
                    .children(rows),
            ))
            .into_any_element()
    }

    pub(crate) fn render_block(
        &self,
        options: NodeRenderOptions,
        node_cx: &NodeContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let ix = options.ix;
        let mb = if options.in_list || options.is_last {
            rems(0.)
        } else {
            node_cx.style.paragraph_gap
        };

        match self {
            BlockNode::Root { children, .. } => div()
                .id(("div", ix))
                .children(children.into_iter().enumerate().map(move |(ix, node)| {
                    node.render_block(NodeRenderOptions { ix, ..options }, node_cx, window, cx)
                }))
                .into_any_element(),
            BlockNode::Paragraph(paragraph) => div()
                .id(("p", ix))
                .pb(mb)
                .child(paragraph.render(None, node_cx, window, cx))
                .into_any_element(),
            BlockNode::Heading {
                level, children, ..
            } => {
                let (text_size, font_weight) = match level {
                    1 => (rems(2.), FontWeight::BOLD),
                    2 => (rems(1.5), FontWeight::SEMIBOLD),
                    3 => (rems(1.25), FontWeight::SEMIBOLD),
                    4 => (rems(1.125), FontWeight::SEMIBOLD),
                    5 => (rems(1.), FontWeight::SEMIBOLD),
                    6 => (rems(1.), FontWeight::MEDIUM),
                    _ => (rems(1.), FontWeight::NORMAL),
                };

                let mut text_size = text_size.to_pixels(node_cx.style.heading_base_font_size);
                if let Some(f) = node_cx.style.heading_font_size.as_ref() {
                    text_size = (f)(*level, node_cx.style.heading_base_font_size);
                }

                div()
                    .id(SharedString::from(format!("h{}-{}", level, ix)))
                    .pb(rems(0.3))
                    .whitespace_normal()
                    .text_size(text_size)
                    .font_weight(font_weight)
                    .child(children.render(None, node_cx, window, cx))
                    .into_any_element()
            }
            BlockNode::Blockquote { children, .. } => div()
                .w_full()
                .pb(mb)
                .child(
                    div()
                        .id(("blockquote", ix))
                        .w_full()
                        .text_color(cx.theme().muted_foreground)
                        .border_l_3()
                        .border_color(cx.theme().secondary_active)
                        .px_4()
                        .children({
                            let children_len = children.len();
                            children.into_iter().enumerate().map(move |(index, c)| {
                                let is_last = index == children_len - 1;
                                c.render_block(options.is_last(is_last), node_cx, window, cx)
                            })
                        }),
                )
                .into_any_element(),
            BlockNode::List {
                children, ordered, ..
            } => v_flex()
                .id((if *ordered { "ol" } else { "ul" }, ix))
                .w_full()
                .min_w_0()
                .pb(mb)
                .children({
                    let mut items = Vec::with_capacity(children.len());
                    let mut item_index = 0;
                    for (ix, item) in children.into_iter().enumerate() {
                        let is_item = item.is_list_item();

                        items.push(Self::render_list_item(
                            item,
                            item_index,
                            NodeRenderOptions {
                                ix,
                                ordered: *ordered,
                                ..options
                            },
                            node_cx,
                            window,
                            cx,
                        ));

                        if is_item {
                            item_index += 1;
                        }
                    }
                    items
                })
                .into_any_element(),
            BlockNode::CodeBlock(code_block) => code_block.render(&options, node_cx, window, cx),
            BlockNode::Custom(node) => {
                let inner = match node_cx.markdown_extensions.render_block(node, window, cx) {
                    Some(rendered) => rendered,
                    None => div().child(node.as_text().to_string()).into_any_element(),
                };

                div().pb(mb).child(inner).into_any_element()
            }
            BlockNode::Table { .. } => {
                Self::render_table(self, &options, node_cx, window, cx).into_any_element()
            }
            BlockNode::HorizontalRule { .. } => div()
                .pb(mb)
                .child(div().id("horizontal-rule").bg(cx.theme().border).h(px(2.)))
                .into_any_element(),
            BlockNode::Break { .. } => div().id("break").into_any_element(),
            BlockNode::Unknown { .. } | BlockNode::Definition { .. } => div().into_any_element(),
            _ => {
                if cfg!(debug_assertions) {
                    tracing::warn!("unknown implementation: {:?}", self);
                }

                div().into_any_element()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "tree-sitter")]
    use crate::{
        Theme, ThemeMode,
        text::{TextView, TextViewState},
    };
    #[cfg(feature = "tree-sitter")]
    use gpui::{AppContext as _, Context, Entity, Render, TestAppContext, VisualTestContext};

    #[cfg(feature = "tree-sitter")]
    fn cached_highlight_theme(block: &CodeBlock) -> Option<Arc<HighlightTheme>> {
        block
            .styles
            .lock()
            .ok()
            .and_then(|styles| styles.as_ref().map(|styles| styles.highlight_theme.clone()))
    }

    #[test]
    fn code_block_equality_includes_code_content() {
        let first = CodeBlock::new("let value = 1;".into(), Some("rust".into()), None::<Span>);
        let second = CodeBlock::new("let value = 2;".into(), Some("rust".into()), None::<Span>);

        assert_ne!(first, second);
        assert_ne!(first.content_digest(), second.content_digest());
        assert_eq!(first.content_digest(), first.clone().content_digest());
    }

    #[cfg(feature = "tree-sitter")]
    #[test]
    fn code_block_highlighter_cache_refreshes_after_language_registration() {
        let lang = SharedString::from("json-cache-test");
        let theme = HighlightTheme::default_light();

        CODE_BLOCK_HIGHLIGHTERS.with(|cache| {
            cache.borrow_mut().remove(&lang);
        });

        let unknown_block =
            CodeBlock::new("{\"value\": 1}".into(), Some(lang.clone()), None::<Span>);
        _ = unknown_block.styles(&theme);

        let cached_language = CODE_BLOCK_HIGHLIGHTERS.with(|cache| {
            cache
                .borrow()
                .get(&lang)
                .map(|highlighter| highlighter.language().clone())
        });
        assert_eq!(cached_language.as_deref(), Some("text"));

        LanguageRegistry::singleton().register(
            lang.as_ref(),
            &crate::highlighter::LanguageConfig::new(
                lang.clone(),
                tree_sitter_json::LANGUAGE.into(),
                vec![],
                r#"
                    (string) @string
                    (number) @number
                    (pair key: (string) @property)
                "#,
                "",
                "",
            ),
        );

        let registered_block =
            CodeBlock::new("{\"value\": 2}".into(), Some(lang.clone()), None::<Span>);
        _ = registered_block.styles(&theme);

        let cached_language = CODE_BLOCK_HIGHLIGHTERS.with(|cache| {
            cache
                .borrow()
                .get(&lang)
                .map(|highlighter| highlighter.language().clone())
        });
        assert_eq!(cached_language.as_deref(), Some(lang.as_ref()));
    }

    #[cfg(feature = "tree-sitter")]
    #[test]
    fn code_block_styles_follow_the_current_highlight_theme() {
        let lang = SharedString::from("json-theme-cache-test");
        let light_theme = HighlightTheme::default_light();
        let dark_theme = HighlightTheme::default_dark();
        let code = SharedString::from(r#"{"value": 42}"#);
        let number_range = code.find("42").unwrap()..code.find("42").unwrap() + 2;

        let light_number = light_theme.style("number").and_then(|style| style.color);
        let dark_number = dark_theme.style("number").and_then(|style| style.color);
        assert_ne!(
            light_number, dark_number,
            "the test themes must use different number colors"
        );

        CODE_BLOCK_HIGHLIGHTERS.with(|cache| {
            cache.borrow_mut().remove(&lang);
        });
        LanguageRegistry::singleton().register(
            lang.as_ref(),
            &crate::highlighter::LanguageConfig::new(
                lang.clone(),
                tree_sitter_json::LANGUAGE.into(),
                vec![],
                "(number) @number",
                "",
                "",
            ),
        );

        let block = CodeBlock::new(code.clone(), Some(lang), None::<Span>);
        let light_styles = block.styles(&light_theme);
        let cached_light_theme = cached_highlight_theme(&block).unwrap();
        assert!(Arc::ptr_eq(&cached_light_theme, &light_theme));

        let equivalent_light_theme = Arc::new(light_theme.as_ref().clone());
        let repeated_light_styles = block.styles(&equivalent_light_theme);
        assert_eq!(repeated_light_styles, light_styles);
        assert!(
            Arc::ptr_eq(&repeated_light_styles, &light_styles),
            "unchanged styles share storage"
        );
        assert!(
            Arc::ptr_eq(
                &cached_highlight_theme(&block).unwrap(),
                &equivalent_light_theme
            ),
            "an equivalent replacement should become the cache identity"
        );
        assert_eq!(block.styles(&equivalent_light_theme), light_styles);

        let dark_styles = block.styles(&dark_theme);
        assert_eq!(
            cached_highlight_theme(&block).as_deref(),
            Some(dark_theme.as_ref())
        );

        let color_for_number = |styles: &[(Range<usize>, HighlightStyle)]| -> Option<Hsla> {
            styles
                .iter()
                .find(|(range, _)| {
                    range.start <= number_range.start && range.end >= number_range.end
                })
                .and_then(|(_, style)| style.color)
        };

        assert_eq!(color_for_number(&light_styles), light_number);
        assert_eq!(
            color_for_number(&dark_styles),
            dark_number,
            "a theme change must not reuse syntax styles from the previous theme"
        );
    }

    #[cfg(feature = "tree-sitter")]
    #[gpui::test]
    fn rendered_markdown_code_block_follows_theme_without_reparsing(cx: &mut TestAppContext) {
        struct CodeBlockThemeRoot {
            text_view: Entity<TextViewState>,
        }

        impl Render for CodeBlockThemeRoot {
            fn render(
                &mut self,
                _window: &mut Window,
                _cx: &mut Context<Self>,
            ) -> impl IntoElement {
                div().w(px(480.)).child(TextView::new(&self.text_view))
            }
        }

        let lang = SharedString::from("json-theme-render-test");
        LanguageRegistry::singleton().register(
            lang.as_ref(),
            &crate::highlighter::LanguageConfig::new(
                lang.clone(),
                tree_sitter_json::LANGUAGE.into(),
                vec![],
                "(number) @number",
                "",
                "",
            ),
        );

        cx.update(crate::init);
        let markdown = format!("```{lang}\n{{\"value\": 42}}\n```");
        let (view, cx) = cx.add_window_view(|_, cx| CodeBlockThemeRoot {
            text_view: cx.new(|cx| TextViewState::markdown(&markdown, cx)),
        });
        let cx: &mut VisualTestContext = cx;

        cx.run_until_parked();
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });

        let light_theme = cx.update(|_, cx| cx.theme().highlight_theme.clone());
        let light_block = view.read_with(cx, |root, cx| {
            let state = root.text_view.read(cx);
            let BlockNode::CodeBlock(block) = &state.parsed_content.document.blocks[0] else {
                panic!("expected a code block");
            };

            block.clone()
        });
        let cached_light_theme = cached_highlight_theme(&light_block)
            .expect("initial render should populate the highlight cache");
        assert_eq!(cached_light_theme.as_ref(), light_theme.as_ref());

        cx.update(|window, cx| {
            Theme::change(ThemeMode::Dark, Some(&mut *window), cx);
            let _ = window.draw(cx);
        });

        let dark_theme = cx.update(|_, cx| cx.theme().highlight_theme.clone());
        let dark_block = view.read_with(cx, |root, cx| {
            let state = root.text_view.read(cx);
            let BlockNode::CodeBlock(block) = &state.parsed_content.document.blocks[0] else {
                panic!("expected a code block");
            };

            block.clone()
        });
        let cached_dark_theme = cached_highlight_theme(&dark_block)
            .expect("theme-change render should refresh the highlight cache");

        assert_ne!(
            light_theme.as_ref(),
            dark_theme.as_ref(),
            "the test themes must have distinct highlight palettes"
        );
        assert!(
            Arc::ptr_eq(&dark_block.styles, &light_block.styles),
            "changing the theme must not require reparsing the Markdown document"
        );
        assert_eq!(cached_dark_theme.as_ref(), dark_theme.as_ref());
    }
}
