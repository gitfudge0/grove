//! GUI color tokens derived live from the active [`grove_core::theme`]. Missing surfaces are synthesized by blending the base colors.
//! Blending happens in sRGB (`gpui::Rgba`), converting to `Hsla` only at the end — blending in HSL space would shift hues across every theme.

#![allow(non_snake_case)]
// File-level: this module is the colour-role vocabulary — a role is declared because the palette defines it, not because a widget draws it today.
#![allow(dead_code)]

use std::{cell::RefCell, sync::Arc};

use gpui::{BorrowAppContext as _, Hsla, Rgba, WindowAppearance};
use grove_core::theme;
pub(crate) mod campfire;

pub const DEFAULT_DARK_THEME: &str = "grove-dark";
pub const DEFAULT_LIGHT_THEME: &str = "grove-light";

/// Semantic application roles; these are deliberately separate from ANSI colors.
#[derive(Clone, Copy)]
enum ChromeRole {
    Background,
    Rail,
    Strip,
    Hover,
    Border,
    StrongBorder,
    Foreground,
    Supporting,
    Quiet,
    Info,
    Agent,
    Success,
    Warning,
    Field,
    Error,
    Switch,
    Scrim,
    StatusInfo,
    StatusSuccess,
    StatusWarning,
    StatusError,
    StatusNeutral,
}

struct ResolvedChrome {
    light: bool,
    grove: bool,
    background: Rgba,
    foreground: Rgba,
    colors: Option<[Hsla; 22]>,
}

impl ResolvedChrome {
    fn from_theme(theme: &theme::Theme) -> Self {
        Self {
            light: theme.kind == theme::ThemeKind::Light,
            grove: theme.name.starts_with("grove-")
                || grove_core::app_theme::by_id(&theme.name).is_none(),
            background: ic(theme.bg),
            foreground: ic(theme.fg),
            colors: None,
        }
    }

    fn resolved(mut self) -> Self {
        use ChromeRole::{
            Agent, Background, Border, Error, Field, Foreground, Hover, Info, Quiet, Rail, Scrim,
            Strip, StrongBorder, Success, Supporting, Switch, Warning,
        };
        self.colors = Some(
            [
                Background,
                Rail,
                Strip,
                Hover,
                Border,
                StrongBorder,
                Foreground,
                Supporting,
                Quiet,
                Info,
                Agent,
                Success,
                Warning,
                Field,
                Error,
                Switch,
                Scrim,
                ChromeRole::StatusInfo,
                ChromeRole::StatusSuccess,
                ChromeRole::StatusWarning,
                ChromeRole::StatusError,
                ChromeRole::StatusNeutral,
            ]
            .map(|role| self.color(role)),
        );
        self
    }

    fn color(&self, role: ChromeRole) -> Hsla {
        use ChromeRole::{
            Agent, Background, Border, Error, Field, Foreground, Hover, Info, Quiet, Rail, Scrim,
            Strip, StrongBorder, Success, Supporting, Switch, Warning,
        };
        if let Some(colors) = &self.colors {
            return colors[role as usize];
        }
        let status_base = match role {
            ChromeRole::StatusInfo => Some(Info),
            ChromeRole::StatusSuccess => Some(Success),
            ChromeRole::StatusWarning => Some(Warning),
            ChromeRole::StatusError => Some(Error),
            ChromeRole::StatusNeutral => Some(Supporting),
            _ => None,
        };
        if let Some(base) = status_base {
            return self
                .readable_on(self.color(base).into(), &self.status_surfaces())
                .into();
        }
        let rgb = |dark, light| gpui::rgb(if self.light { light } else { dark });
        if self.grove {
            return match role {
                Background => rgb(0x111111, 0xffffff),
                Rail => rgb(0x171716, 0xf7f7f8),
                Strip => rgb(0x111111, 0xf7f7f8),
                Hover => rgb(0x232327, 0xededee),
                Border => rgb(0x34343a, 0xdedee0),
                StrongBorder => rgb(0x515158, 0xc3c3c7),
                Foreground => rgb(0xf7f7f8, 0x141416),
                Supporting => rgb(0xaaaab2, 0x66666d),
                Quiet => rgb(0x707078, 0x707078),
                Info => rgb(0x79a9e8, 0x79a9e8),
                Agent => rgb(0x8b5cf6, 0x7c3aed),
                Success => rgb(0x78d98b, 0x78d98b),
                Warning => rgb(0xe0ad63, 0xe0ad63),
                Field => rgb(0x1b1b1b, 0xefefef),
                Error => rgb(0xef7d8e, 0xb6384c),
                Switch => rgb(0x39b76c, 0x39b76c),
                Scrim => rgb(0x0d0d0f, 0x141416),
                ChromeRole::StatusInfo
                | ChromeRole::StatusSuccess
                | ChromeRole::StatusWarning
                | ChromeRole::StatusError
                | ChromeRole::StatusNeutral => {
                    unreachable!("status roles resolve before base roles")
                }
            }
            .into();
        }
        // Surface hierarchy derives from each catalog's base neutrals. Status hues
        // retain Grove's meaning and use accessible foregrounds on light themes.
        let result = match role {
            Background => self.background,
            Foreground => self.foreground,
            Rail | Strip => mix(self.background, self.foreground, 0.025),
            Hover => mix(self.background, self.foreground, 0.10),
            Field => mix(self.background, self.foreground, 0.055),
            Border => mix(self.background, self.foreground, 0.20),
            StrongBorder => mix(self.background, self.foreground, 0.34),
            Supporting => mix(self.background, self.foreground, 0.78),
            Quiet => mix(self.background, self.foreground, 0.65),
            Info => rgb(0x79a9e8, 0x2465a5),
            Agent => rgb(0xa78bfa, 0x7c3aed),
            Success | Switch => rgb(0x78d98b, 0x237a42),
            Warning => rgb(0xe0ad63, 0x896009),
            Error => rgb(0xef7d8e, 0xb6384c),
            Scrim => rgb(0x0d0d0f, 0x141416),
            ChromeRole::StatusInfo
            | ChromeRole::StatusSuccess
            | ChromeRole::StatusWarning
            | ChromeRole::StatusError
            | ChromeRole::StatusNeutral => unreachable!("status roles resolve before base roles"),
        };
        match role {
            Foreground | Supporting | Quiet | Info | Agent | Success | Warning | Error => {
                self.readable(result).into()
            }
            _ => result.into(),
        }
    }

    fn readable(&self, candidate: Rgba) -> Rgba {
        let surfaces = [
            self.background,
            mix(self.background, self.foreground, 0.055),
            mix(self.background, self.foreground, 0.10),
        ];
        self.readable_on(candidate, &surfaces)
    }

    // Status labels appear on base surfaces as well as neutral selected rows.
    fn status_surfaces(&self) -> [Rgba; 8] {
        let surfaces = [
            ChromeRole::Background,
            ChromeRole::Rail,
            ChromeRole::Field,
            ChromeRole::Hover,
        ]
        .map(|role| self.color(role).into());
        let foreground = self.color(ChromeRole::Foreground).into();
        [
            surfaces[0],
            surfaces[1],
            surfaces[2],
            surfaces[3],
            mix(surfaces[0], foreground, 0.14),
            mix(surfaces[1], foreground, 0.14),
            mix(surfaces[2], foreground, 0.14),
            mix(surfaces[3], foreground, 0.14),
        ]
    }

    fn readable_on(&self, candidate: Rgba, surfaces: &[Rgba]) -> Rgba {
        let endpoint = gpui::rgb(if self.light { 0x000000 } else { 0xffffff });
        for step in 0..=100 {
            let color = mix(candidate, endpoint, step as f32 / 100.0);
            if surfaces
                .iter()
                .all(|background| contrast(color, *background) >= 4.5)
            {
                return color;
            }
        }
        endpoint
    }
}

fn contrast(a: Rgba, b: Rgba) -> f32 {
    let linear = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let luminance = |c: Rgba| 0.2126 * linear(c.r) + 0.7152 * linear(c.g) + 0.0722 * linear(c.b);
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

thread_local! {
    static CHROME: RefCell<Option<(u64, ResolvedChrome)>> = const { RefCell::new(None) };
    static HIGHLIGHT: RefCell<Option<(u64, Arc<gpui_component::highlighter::HighlightTheme>)>> = const { RefCell::new(None) };
}

/// Resolve the bundled catalog without reading or changing the host's active theme.
#[cfg(test)]
fn browser_themes() -> Vec<serde_json::Value> {
    use ChromeRole::*;
    fn hex(color: Hsla) -> String {
        let c: Rgba = color.into();
        let [r, g, b] = [c.r, c.g, c.b].map(|v| (v * 255.).round() as u8);
        format!("#{r:02x}{g:02x}{b:02x}")
    }
    grove_core::app_theme::CATALOG.iter().map(|item| {
        let t = item.terminal();
        let chrome = ResolvedChrome::from_theme(&t).resolved();
        let role = |r| hex(chrome.color(r));
        let ansi: Vec<_> = (0..16).filter_map(|i| {
            crate::terminal::colors::resolve(grove_terminal::TermColor::Ansi(i), &t).map(hex)
        }).collect();
        serde_json::json!({
            "id": item.id, "label": item.label,
            "scheme": if chrome.light { "light" } else { "dark" },
            "colors": {
                "bg": role(Background), "rail": role(Rail), "ink": role(Foreground),
                "muted": role(Supporting), "line": role(Border), "hover": role(Hover),
                "surface": role(Field), "active": role(Border), "accent": role(StatusInfo),
                "success": role(StatusSuccess), "warning": role(StatusWarning), "danger": role(StatusError)
            },
            "ansi": ansi, "fg": hex(fg_of(&t).into())
        })
    }).collect()
}

/// Swatches resolve the same semantic neutrals as live chrome, without activation.
pub fn swatches(palette: &theme::Theme) -> [Hsla; 4] {
    let chrome = ResolvedChrome::from_theme(palette);
    [
        chrome.color(ChromeRole::Background),
        chrome.color(ChromeRole::Foreground),
        chrome.color(ChromeRole::Info),
        chrome.color(ChromeRole::Agent),
    ]
}

fn chrome(role: ChromeRole) -> Hsla {
    let generation = theme::generation();
    CHROME.with(|cache| {
        if cache
            .borrow()
            .as_ref()
            .is_none_or(|(cached, _)| *cached != generation)
        {
            *cache.borrow_mut() = Some((
                generation,
                theme::with_current(|theme| ResolvedChrome::from_theme(theme).resolved()),
            ));
        }
        cache.borrow().as_ref().map_or_else(
            || theme::with_current(|t| ResolvedChrome::from_theme(t).color(role)),
            |(_, palette)| palette.color(role),
        )
    })
}

pub fn BORDER_STRONG() -> Hsla {
    chrome(ChromeRole::StrongBorder)
}
pub fn WINDOW_CLOSE() -> Hsla {
    gpui::rgb(0xff5f57).into()
}
pub fn WINDOW_MINIMIZE() -> Hsla {
    gpui::rgb(0xfebc2e).into()
}
pub fn WINDOW_FULLSCREEN() -> Hsla {
    gpui::rgb(0x28c840).into()
}
pub fn WINDOW_CONTROL_GLYPH() -> Hsla {
    gpui::rgb(0x141416).into()
}

const BLACK: Rgba = Rgba {
    r: 0.0,
    g: 0.0,
    b: 0.0,
    a: 1.0,
};

/// Public so a theme editor can render draft-theme swatches without going through `theme::current()`.
pub fn ic(c: theme::Color) -> Rgba {
    match c {
        theme::Color::Rgb(r, g, b) => Rgba {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: 1.0,
        },
    }
}

/// Component-wise lerp on sRGB floats — never in HSL space.
fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a,
    }
}

/// Ordered commit-density colors on the card surface. Resolve every frame so
/// switching themes updates every cell and its legend together.
pub fn CONTRIBUTION_HEATMAP() -> [Hsla; 5] {
    contribution_heatmap(FIELD_FILL().into(), GREEN().into(), FG().into()).map(Into::into)
}

fn contribution_heatmap(surface: Rgba, accent: Rgba, foreground: Rgba) -> [Rgba; 5] {
    let empty = mix(surface, foreground, 0.06);
    let mut endpoint = accent;
    if contrast(empty, endpoint) < 7.0 {
        // Some light palettes deliberately use a soft foreground. Extend the
        // activity hue toward the higher-contrast neutral instead of allowing
        // the top density levels to collapse into the same color.
        let black = gpui::rgb(0x000000);
        let white = gpui::rgb(0xffffff);
        let pole = if contrast(empty, black) > contrast(empty, white) {
            black
        } else {
            white
        };
        let mut amount = 0.0;
        while contrast(empty, endpoint) < 7.0 && amount < 1.0 {
            amount = (amount + 0.05_f32).min(1.0);
            endpoint = mix(accent, pole, amount);
        }
    }
    let max = contrast(empty, endpoint);
    [1.0_f32, 3.0, 4.0, 5.5, 7.0].map(|target| {
        if target == 1.0 {
            return empty;
        }
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..24 {
            let mid = f32::midpoint(lo, hi);
            if contrast(empty, mix(empty, endpoint, mid)) < target.min(max) {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        mix(empty, endpoint, hi)
    })
}

fn alpha_rgba(c: Rgba, a: f32) -> Rgba {
    Rgba { a, ..c }
}

/// The sanctioned way to tint a token — prefer over an inline `Hsla { a: .., ..c::TOKEN() }`, which hides tint sites from a grep.
pub fn alpha(c: Hsla, a: f32) -> Hsla {
    Hsla { a, ..c }
}

fn base_bg() -> Rgba {
    theme::with_current(|t| ic(t.bg))
}
fn base_fg() -> Rgba {
    theme::with_current(|t| ic(t.fg))
}

pub fn BG() -> Hsla {
    chrome(ChromeRole::Background)
}

pub fn BG_RAIL() -> Hsla {
    chrome(ChromeRole::Rail)
}

pub fn BG_STRIP() -> Hsla {
    chrome(ChromeRole::Strip)
}

pub fn BG_HOVER() -> Hsla {
    chrome(ChromeRole::Hover)
}

/// Neutral fill for selected menu items and keyboard navigation.
pub fn MENU_HOVER() -> Hsla {
    chrome(ChromeRole::Hover)
}

pub fn BG_HL() -> Hsla {
    chrome(ChromeRole::Hover)
}

pub fn BORDER() -> Hsla {
    chrome(ChromeRole::Border)
}
pub fn BORDER_SOFT() -> Hsla {
    alpha(FG(), if !is_dark() { 0.09 } else { 0.08 })
}

/// Dark themes dim toward black; light themes dim toward the foreground so the wash stays visible on near-white backgrounds.
pub fn SCRIM() -> Hsla {
    alpha(
        chrome(ChromeRole::Scrim),
        if !is_dark() { 0.38 } else { 0.76 },
    )
}

/// Black at an alpha, not a theme-color blend — a shadow tinted with the palette would read as a glow.
pub fn PANEL_SHADOW() -> Hsla {
    theme::with_current(|t| alpha_rgba(BLACK, if is_dark_of(t) { 0.35 } else { 0.18 })).into()
}

/// Views pick geometry (shadow offset/blur) by this; colour forks stay inside this module.
pub fn is_dark() -> bool {
    theme::with_current(is_dark_of)
}

pub fn FG() -> Hsla {
    chrome(ChromeRole::Foreground)
}
pub fn FG_DIM() -> Hsla {
    chrome(ChromeRole::Supporting)
}
pub fn FG_MUTE() -> Hsla {
    chrome(ChromeRole::Quiet)
}

/// Claude's authored orange, from https://claude.com/favicon.svg.
pub fn CLAUDE_BRAND() -> Hsla {
    gpui::rgb(0xD97757).into()
}

/// OpenAI's Blossom uses monochrome artwork, never a semantic accent.
/// https://openai.com/brand/ — “Don't add any colors to the Blossom.”
pub fn OPENAI_BRAND() -> Hsla {
    gpui::rgb(if is_dark() { 0xFFFFFF } else { 0x000000 }).into()
}

pub fn BLUE() -> Hsla {
    chrome(ChromeRole::Info)
}
/// The ambient focus treatment belongs only to the two built-in Grove themes.
pub fn composer_focus_glow_enabled() -> bool {
    theme::with_current(|theme| {
        matches!(
            theme.name.as_ref(),
            DEFAULT_DARK_THEME | DEFAULT_LIGHT_THEME
        )
    })
}

/// Restrained blue writing-focus light; shared motion modulates its opacity.
pub fn COMPOSER_FOCUS_GLOW() -> Hsla {
    alpha(
        gpui::rgb(if is_dark() { 0x2852e7 } else { 0x416ef5 }).into(),
        if is_dark() { 0.32 } else { 0.16 },
    )
}

pub fn CYAN() -> Hsla {
    BLUE()
}
pub fn MAGENTA() -> Hsla {
    chrome(ChromeRole::Agent)
}
/// Keep native editor, Markdown and selection colors in Grove's single palette.
/// Called at startup and on every appearance change.
pub fn sync_component_theme(cx: &mut gpui::App) {
    let theme = gpui_component::Theme::global_mut(cx);
    theme.mode = if is_dark() {
        gpui_component::ThemeMode::Dark
    } else {
        gpui_component::ThemeMode::Light
    };
    theme.highlight_theme = highlight_theme();
    theme.foreground = FG();
    theme.background = BG();
    theme.popover = SURFACE_RAISED();
    theme.popover_foreground = FG();
    theme.muted_foreground = FG_DIM();
    theme.muted = FIELD_FILL();
    // Markdown inline code and selected/focused component fills share this neutral role.
    theme.accent = MENU_HOVER();
    theme.accent_foreground = FG();
    theme.input = FIELD_FILL();
    theme.border = BORDER();
    theme.ring = SEL_RING();
    theme.danger = FORM_ERROR();
    theme.button_danger = FORM_ERROR();
    theme.button_danger_foreground = BG();
    theme.button_danger_hover = FORM_ERROR();
    theme.button_danger_active = FORM_ERROR();
    theme.button_primary = FG();
    theme.button_primary_hover = FG();
    theme.button_primary_active = FG();
    theme.button_primary_foreground = BG();
    theme.button_secondary = FIELD_FILL();
    theme.button_secondary_hover = FIELD_FILL();
    theme.button_secondary_active = FIELD_FILL();
    theme.button_secondary_foreground = FG();
    theme.caret = FG();
    theme.selection = TEXT_SELECTION();
    theme.link = BLUE();
    // Vendor components consume both the legacy color fields and semantic
    // tokens (Root background, Markdown code blocks, menus and selections).
    // Publish one palette to both representations after applying our overrides.
    theme.tokens = theme.colors.into();
    theme.font_family = crate::fonts::UI_FAMILY.into();
    theme.mono_font_family = crate::fonts::MONO_FAMILY.into();
}

/// Legible semantic status foregrounds, including neutral selected surfaces.
/// Base accent roles remain available for meters, fills and decorative glyphs.
pub fn STATUS_INFO() -> Hsla {
    chrome(ChromeRole::StatusInfo)
}
pub fn STATUS_SUCCESS() -> Hsla {
    chrome(ChromeRole::StatusSuccess)
}
pub fn STATUS_WARNING() -> Hsla {
    chrome(ChromeRole::StatusWarning)
}
pub fn STATUS_ERROR() -> Hsla {
    chrome(ChromeRole::StatusError)
}

pub fn STATUS_NEUTRAL() -> Hsla {
    chrome(ChromeRole::StatusNeutral)
}

pub fn GREEN() -> Hsla {
    chrome(ChromeRole::Success)
}
/// The "needs input" accent — warmer than YELLOW so it reads as a call to action next to green/working.
pub fn AMBER() -> Hsla {
    chrome(ChromeRole::Warning)
}
fn amber_rgba() -> Rgba {
    theme::with_current(|t| mix(ic(t.yellow), ic(t.red), 0.25))
}
/// Fill behind a row whose session is waiting on you; shared by the sidebar and launcher waiting rows, hence a token not a module constant.
pub fn AMBER_ROW_TINT() -> Hsla {
    alpha(AMBER(), 0.12)
}
pub fn YELLOW() -> Hsla {
    AMBER()
}
pub fn RED() -> Hsla {
    FORM_ERROR()
}

/// Active fill for a danger-flavored segmented control (e.g. "skip permissions"), distinct from the neutral `BG_HL()`.
pub fn RED_WASH() -> Hsla {
    alpha(RED(), 0.16)
}

pub fn DIFF_ADD_BG() -> Hsla {
    alpha(GREEN(), 0.12)
}
pub fn DIFF_DEL_BG() -> Hsla {
    alpha(RED(), 0.12)
}

fn cyan_rgba() -> Rgba {
    theme::with_current(|t| ic(t.cyan))
}

/// Neutral, visible highlight for selectable native conversation and input text.
pub fn TEXT_SELECTION() -> Hsla {
    alpha_rgba(FG().into(), 0.22).into()
}
pub fn SEL_TINT_SOFT() -> Hsla {
    alpha(MAGENTA(), if !is_dark() { 0.10 } else { 0.14 })
}
pub fn SEL_RING() -> Hsla {
    FG()
}

// Palette helpers for PTY cells. Return Rgba (not Hsla) because these are blend inputs.
fn is_dark_of(t: &theme::Theme) -> bool {
    matches!(t.kind, theme::ThemeKind::Dark)
}

pub fn bg_of(t: &theme::Theme) -> Rgba {
    ic(t.bg)
}
pub fn fg_of(t: &theme::Theme) -> Rgba {
    ic(t.fg)
}
pub fn fg_mute_of(t: &theme::Theme) -> Rgba {
    ic(t.comment)
}
pub fn blue_of(t: &theme::Theme) -> Rgba {
    ic(t.blue)
}
pub fn cyan_of(t: &theme::Theme) -> Rgba {
    ic(t.cyan)
}
pub fn magenta_of(t: &theme::Theme) -> Rgba {
    ic(t.magenta)
}
pub fn green_of(t: &theme::Theme) -> Rgba {
    ic(t.green)
}
pub fn yellow_of(t: &theme::Theme) -> Rgba {
    ic(t.yellow)
}
pub fn red_of(t: &theme::Theme) -> Rgba {
    ic(t.red)
}

pub fn bg_rail_of(t: &theme::Theme) -> Rgba {
    let d = if is_dark_of(t) { 0.18 } else { 0.04 };
    mix(ic(t.bg), BLACK, d)
}

/// Used for ANSI color 0 inside PTY content.
pub fn bg_strip_of(t: &theme::Theme) -> Rgba {
    let bg = ic(t.bg);
    if is_dark_of(t) {
        mix(bg, BLACK, 0.32)
    } else {
        mix(bg, BLACK, 0.08)
    }
}

/// Reserved for selected/highlighted PTY regions; `bg_hover_of` reads it.
pub fn bg_hl_of(t: &theme::Theme) -> Rgba {
    ic(t.bg_highlight)
}
pub fn bg_hover_of(t: &theme::Theme) -> Rgba {
    mix(bg_of(t), bg_hl_of(t), 0.55)
}

/// Resolution policy only — the colors themselves live in `grove_core::theme::ACTIVE`.
pub struct ThemeState {
    pub follow_system: bool,
    pub dark_name: String,
    pub light_name: String,
    pub system_mode: WindowAppearance,
    /// Bumped on every change; the terminal element uses it to invalidate its row cache.
    pub generation: u64,
}

impl gpui::Global for ThemeState {}

impl ThemeState {
    pub fn new(follow_system: bool, dark_name: String, light_name: String) -> Self {
        Self {
            follow_system,
            dark_name,
            light_name,
            system_mode: WindowAppearance::default(),
            generation: theme::generation(),
        }
    }

    /// Anything that isn't explicitly light resolves dark.
    pub fn resolve_system_theme_name(&self, mode: WindowAppearance) -> &str {
        match mode {
            WindowAppearance::Light | WindowAppearance::VibrantLight => &self.light_name,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => &self.dark_name,
        }
    }

    /// Unknown names are ignored by grove-core, so the previous theme stays active.
    pub fn set_by_name(cx: &mut gpui::App, name: &str) {
        if grove_core::theme::set_by_name(name) {
            sync_component_theme(cx);
            cx.update_global::<Self, _>(|this, _| this.generation = theme::generation());
            cx.refresh_windows();
        }
    }

    /// Resolve legacy System once, then keep a standalone theme for this run.
    pub fn apply_system_theme(cx: &mut gpui::App) {
        let state = cx.global::<Self>();
        if !state.follow_system {
            return;
        }
        let name = state
            .resolve_system_theme_name(state.system_mode)
            .to_string();
        cx.update_global::<Self, _>(|state, _| state.follow_system = false);
        if cx
            .global::<crate::settings::SettingsState>()
            .store
            .selected_theme
            .is_none()
        {
            let ((), result) =
                crate::settings::SettingsState::update_and_flush_checked(cx, |store| {
                    store.selected_theme = Some(name.clone());
                });
            if let Err(error) = result {
                tracing::warn!(%error, "could not save legacy theme migration; keeping resolved theme for this run");
            }
        }
        Self::set_by_name(cx, &name);
    }

    pub fn set_system_mode(cx: &mut gpui::App, mode: WindowAppearance) {
        cx.update_global::<Self, _>(|this, _| this.system_mode = mode);
        Self::apply_system_theme(cx);
    }
}

#[cfg(test)]
fn set_chrome_light(light: bool) {
    theme::set_by_name(if light {
        DEFAULT_LIGHT_THEME
    } else {
        DEFAULT_DARK_THEME
    });
}

/// Shared syntax adapter for native editors and Markdown. Grove defaults retain
/// their established syntax; named themes use their palette's syntax accents.
pub fn highlight_theme() -> Arc<gpui_component::highlighter::HighlightTheme> {
    let generation = theme::generation();
    HIGHLIGHT.with(|cache| {
        if let Some((cached, value)) = cache.borrow().as_ref() {
            if *cached == generation {
                return value.clone();
            }
        }
        let value = theme::with_current(|palette| {
            let default = if is_dark_of(palette) {
                gpui_component::highlighter::HighlightTheme::default_dark()
            } else {
                gpui_component::highlighter::HighlightTheme::default_light()
            };
            if palette.name.starts_with("grove-")
                || grove_core::app_theme::by_id(&palette.name).is_none()
            {
                return default;
            }
            let mut value = (*default).clone();
            value.name = format!("grove-{}-{}", palette.name, generation);
            value.style.editor_background = Some(BG());
            value.style.editor_foreground = Some(FG());
            value.style.editor_active_line = Some(BG_HOVER());
            value.style.editor_line_number = Some(FG_MUTE());
            value.style.editor_active_line_number = Some(FG_DIM());
            // Recolor every registered scope, including specific subclasses;
            // leaving inherited string.escape/boolean/etc. would leak old colors.
            let mut syntax = serde_json::to_value(&value.style.syntax).unwrap_or_default();
            if let Some(scopes) = syntax.as_object_mut() {
                let chrome = ResolvedChrome::from_theme(palette);
                for (name, style) in scopes {
                    let color =
                        if name.starts_with("comment") || name == "hint" || name == "predictive" {
                            palette.fg_dark
                        } else if name.starts_with("string") {
                            palette.green
                        } else if matches!(name.as_str(), "number" | "boolean" | "constant") {
                            palette.yellow
                        } else if matches!(
                            name.as_str(),
                            "keyword" | "preproc" | "operator" | "tag" | "tag.doctype"
                        ) {
                            palette.magenta
                        } else if matches!(
                            name.as_str(),
                            "function" | "constructor" | "link_text" | "link_uri" | "title"
                        ) {
                            palette.blue
                        } else if matches!(
                            name.as_str(),
                            "type" | "enum" | "variant" | "attribute" | "property"
                        ) {
                            palette.cyan
                        } else {
                            palette.fg
                        };
                    if !style.is_object() {
                        *style = serde_json::json!({});
                    }
                    if let Some(style) = style.as_object_mut() {
                        style.insert(
                            "color".into(),
                            serde_json::json!(Hsla::from(chrome.readable(ic(color)))),
                        );
                    }
                }
            }
            value.style.syntax = serde_json::from_value(syntax).unwrap_or_default();
            Arc::new(value)
        });
        *cache.borrow_mut() = Some((generation, value.clone()));
        value
    })
}

/// Persistent code surface, distinct from both prose and the enclosing input well.
pub fn CODE_FILL() -> Hsla {
    mix(FIELD_FILL().into(), FG().into(), 0.08).into()
}

/// Reference form surface, independent of the terminal palette.
pub fn FIELD_FILL() -> Hsla {
    chrome(ChromeRole::Field)
}
/// Keep an unselected question choice distinct from the neutral selection wash.
pub fn QUESTION_SURFACE() -> Hsla {
    if is_dark() {
        FIELD_FILL()
    } else {
        BG()
    }
}
pub fn SURFACE_RAISED() -> Hsla {
    chrome(ChromeRole::Field)
}
pub fn FORM_ERROR() -> Hsla {
    chrome(ChromeRole::Error)
}

/// Semantic switch and attached validation paint roles.
pub fn SWITCH_ON() -> Hsla {
    chrome(ChromeRole::Switch)
}
pub fn SWITCH_THUMB() -> Hsla {
    gpui::rgb(0xffffff).into()
}
pub fn ERROR_WASH() -> Hsla {
    alpha(FORM_ERROR(), 0.09)
}
pub fn TOOLTIP_BG() -> Hsla {
    theme::with_current(|t| {
        if t.name.starts_with("grove-") || grove_core::app_theme::by_id(&t.name).is_none() {
            gpui::rgb(0x1b1b1b).into()
        } else if is_dark_of(t) {
            FIELD_FILL()
        } else {
            FG()
        }
    })
}
pub fn TOOLTIP_FG() -> Hsla {
    theme::with_current(|t| {
        if t.name.starts_with("grove-") || grove_core::app_theme::by_id(&t.name).is_none() {
            gpui::rgb(0xf7f7f8).into()
        } else if is_dark_of(t) {
            FG()
        } else {
            BG()
        }
    })
}
pub fn TOOLTIP_BORDER() -> Hsla {
    theme::with_current(|t| {
        if t.name.starts_with("grove-") || grove_core::app_theme::by_id(&t.name).is_none() {
            gpui::rgb(0x34343a).into()
        } else {
            BORDER()
        }
    })
}
pub fn TOOLTIP_SHADOW() -> Hsla {
    alpha(gpui::rgb(0).into(), 0.36)
}

/// Quiet source-attached confirmation veil (product/design.md overlay composition).
pub fn QUIET_VEIL() -> Hsla {
    SCRIM().opacity(0.14)
}

#[cfg(test)]
pub(crate) static ACTIVE_THEME_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
#[cfg(test)]
pub(crate) use tests::ActiveThemeGuard;

/// Project identity accents: never used for status, selection or provider marks.
pub fn PROJECT_IDENTITY(index: u8) -> Hsla {
    theme::with_current(|t| {
        let colors = if t.kind == theme::ThemeKind::Light {
            [0x3c776e, 0x8b6138, 0x526888, 0x89546c, 0x61713f, 0x66666d]
        } else {
            [0x8dc7be, 0xdbb68c, 0xa7b8d1, 0xd3a9bb, 0xb6c897, 0xaaaab2]
        };
        ResolvedChrome::from_theme(t)
            .readable(gpui::rgb(colors[usize::from(index) % colors.len()]))
            .into()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_catalog_matches_native_palettes() {
        let entries = browser_themes();
        let js = format!(
            "// Generated by browser_catalog_matches_native_palettes.\nexport const themes = {}\n",
            serde_json::to_string_pretty(&entries).unwrap()
        );
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("web/themes.js");
        if std::env::var_os("GROVE_UPDATE_WEB_THEMES").is_some() {
            std::fs::write(&path, &js).unwrap();
        }
        assert_eq!(
            std::fs::read_to_string(path).unwrap(),
            js,
            "Refresh with GROVE_UPDATE_WEB_THEMES=1"
        );
        assert_eq!(entries.len(), grove_core::app_theme::CATALOG.len());
        for (entry, item) in entries.iter().zip(grove_core::app_theme::CATALOG) {
            assert_eq!(entry["id"], item.id);
            let t = item.terminal();
            let theme::Color::Rgb(r, g, b) = t.red;
            assert_eq!(entry["ansi"][1], format!("#{r:02x}{g:02x}{b:02x}"));
            assert_eq!(entry["ansi"][15], entry["fg"]);
        }
    }

    #[gpui::test]
    fn legacy_system_is_resolved_once_and_same_name_refreshes_all_adapters(
        cx: &mut gpui::TestAppContext,
    ) {
        let _disk = crate::settings::lock_test_config();
        let _lock = ACTIVE_THEME_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _restore = ActiveThemeGuard::capture();
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(crate::settings::SettingsState::new(
                grove_core::storage::Store::default(),
            ));
            cx.set_global(ThemeState::new(
                true,
                DEFAULT_DARK_THEME.into(),
                DEFAULT_LIGHT_THEME.into(),
            ));
            ThemeState::set_system_mode(cx, WindowAppearance::Light);
            assert_eq!(theme::current().name, "grove-light");
            assert!(!cx.global::<ThemeState>().follow_system);
            ThemeState::set_system_mode(cx, WindowAppearance::Dark);
            assert_eq!(theme::current().name, "grove-light");
            ThemeState::set_by_name(cx, "nord");
            let before = cx.global::<ThemeState>().generation;
            let syntax = highlight_theme();
            ThemeState::set_by_name(cx, "nord");
            assert!(cx.global::<ThemeState>().generation > before);
            assert_eq!(cx.global::<ThemeState>().generation, theme::generation());
            assert!(!Arc::ptr_eq(&syntax, &highlight_theme()));
            let component = gpui_component::Theme::global(cx);
            assert_eq!(component.foreground, FG());
            assert_eq!(component.background, BG());
            assert_eq!(component.highlight_theme, highlight_theme());
        });
    }

    #[gpui::test]
    fn component_inline_code_contrast_tracks_appearance(cx: &mut gpui::TestAppContext) {
        let _lock = ACTIVE_THEME_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _restore = ActiveThemeGuard::capture();
        cx.update(|cx| {
            gpui_component::init(cx);
            // Switch back as well: changing mode alone leaves the old accent behind.
            for light in [false, true, false] {
                assert!(theme::set_by_name(if light {
                    DEFAULT_LIGHT_THEME
                } else {
                    DEFAULT_DARK_THEME
                }));
                set_chrome_light(light);
                sync_component_theme(cx);
                let component = gpui_component::Theme::global(cx);
                let syntax = if light {
                    gpui_component::highlighter::HighlightTheme::default_light()
                } else {
                    gpui_component::highlighter::HighlightTheme::default_dark()
                };
                assert_eq!(component.highlight_theme, syntax);
                assert_eq!(component.accent, MENU_HOVER());
                assert_eq!(component.accent_foreground, FG());
                assert_eq!(component.tokens.popover, SURFACE_RAISED().into());
                assert_eq!(component.tokens.accent, MENU_HOVER().into());
                assert_eq!(component.tokens.background, BG().into());
                assert_eq!(component.tokens.muted, FIELD_FILL().into());
                assert_eq!(component.tokens.selection, TEXT_SELECTION().into());
                assert_eq!(component.tokens.border, BORDER().into());
                assert_eq!(component.popover_foreground, FG());
                let linear = |v: f32| {
                    if v <= 0.04045 {
                        v / 12.92
                    } else {
                        ((v + 0.055) / 1.055).powf(2.4)
                    }
                };
                let luminance = |color: Rgba| {
                    0.2126 * linear(color.r) + 0.7152 * linear(color.g) + 0.0722 * linear(color.b)
                };
                for (role, foreground, background) in [
                    ("inline code", component.foreground, component.accent),
                    (
                        "popup",
                        component.popover_foreground,
                        *component.tokens.popover,
                    ),
                    (
                        "popup selected row",
                        component.accent_foreground,
                        component.accent,
                    ),
                ] {
                    let (fg, bg) = (luminance(foreground.into()), luminance(background.into()));
                    let contrast = (fg.max(bg) + 0.05) / (fg.min(bg) + 0.05);
                    assert!(
                        contrast >= 4.5,
                        "{role} contrast {contrast} with light={light}"
                    );
                }
            }
        });
    }

    fn lum_rgba(c: Rgba) -> f32 {
        0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
    }

    /// Restores the pre-test active theme, even on panic.
    pub(crate) struct ActiveThemeGuard(theme::Theme);
    impl ActiveThemeGuard {
        pub(crate) fn capture() -> Self {
            Self(theme::current())
        }
    }
    impl Drop for ActiveThemeGuard {
        fn drop(&mut self) {
            theme::set(self.0.clone());
        }
    }

    #[test]
    fn composer_glow_is_exclusive_to_grove_dark_and_light() {
        let _lock = ACTIVE_THEME_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _restore = ActiveThemeGuard::capture();
        for item in grove_core::app_theme::CATALOG {
            let theme = item.terminal();
            let expected = matches!(theme.name.as_ref(), "grove-dark" | "grove-light");
            theme::set(theme);
            assert_eq!(composer_focus_glow_enabled(), expected, "{}", item.label);
        }
        // A copied/custom Grove palette must not inherit the built-in effect.
        let mut custom = theme::by_name("grove-dark").unwrap();
        custom.name = "grove-custom".into();
        theme::set(custom);
        assert!(!composer_focus_glow_enabled());
    }

    #[test]
    fn contribution_colors_are_distinct_and_legible_across_all_app_themes() {
        for item in grove_core::app_theme::CATALOG {
            let chrome = ResolvedChrome::from_theme(&item.terminal());
            let colors = contribution_heatmap(
                chrome.color(ChromeRole::Field).into(),
                chrome.color(ChromeRole::Success).into(),
                chrome.color(ChromeRole::Foreground).into(),
            );
            let contrasts = colors.map(|color| contrast(colors[0], color));
            for level in 1..5 {
                assert!(
                    contrasts[level] >= 2.99,
                    "{} level {level}: {}",
                    item.label,
                    contrasts[level]
                );
                assert!(
                    contrasts[level] > contrasts[level - 1] + 0.4,
                    "{} collapsed levels: {:?}",
                    item.label,
                    contrasts
                );
            }
        }
    }

    #[test]
    fn mix_endpoints_and_midpoint() {
        let a = Rgba {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 1.0,
        };
        let b = Rgba {
            r: 1.0,
            g: 0.5,
            b: 0.25,
            a: 1.0,
        };
        assert_eq!(mix(a, b, 0.0).r, 0.0);
        assert_eq!(mix(a, b, 1.0).r, 1.0);
        let m = mix(a, b, 0.5);
        assert!((m.r - 0.5).abs() < 1e-6);
        assert!((m.g - 0.25).abs() < 1e-6);
        assert!((m.b - 0.125).abs() < 1e-6);
    }

    #[test]
    fn mix_clamps_out_of_range_t() {
        let a = ic(theme::Color::Rgb(0, 0, 0));
        let b = ic(theme::Color::Rgb(255, 255, 255));
        assert_eq!(mix(a, b, -1.0).r, 0.0);
        assert_eq!(mix(a, b, 2.0).r, 1.0);
    }

    #[test]
    fn ic_round_trips_known_rgb() {
        for (r, g, b) in [(0, 0, 0), (255, 255, 255), (0x1a, 0x1b, 0x26)] {
            let c = ic(theme::Color::Rgb(r, g, b));
            assert_eq!((c.r * 255.0).round() as u8, r);
            assert_eq!((c.g * 255.0).round() as u8, g);
            assert_eq!((c.b * 255.0).round() as u8, b);
            assert_eq!(c.a, 1.0);
        }
    }

    /// The default active theme is TokyoNight dark (`crates/grove-core/src/theme.rs:695`).
    #[test]
    fn default_terminal_theme_is_tokyonight_with_reference_dark_chrome() {
        let _lock = ACTIVE_THEME_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        theme::with_current(|t| {
            assert_eq!(t.name, "tokyonight");
            assert_eq!(t.bg, theme::Color::Rgb(0x1a, 0x1b, 0x26));
            assert!(is_dark_of(t));
        });
        let _restore = ActiveThemeGuard::capture();
        set_chrome_light(false);
        assert_eq!(rgb_bytes(BG()), [0x11, 0x11, 0x11]);
        assert_eq!(rgb_bytes(FG()), [0xf7, 0xf7, 0xf8]);
    }

    /// AMBER is `mix(yellow, red, 0.25)`, checked against every bundled theme.
    #[test]
    fn amber_sits_between_yellow_and_red() {
        // Reads the live accessors below, so it must serialize against the tests
        // that swap the active theme (pre-existing race; the lock is the file's
        // established guard).
        let _lock = ACTIVE_THEME_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(theme::BUILTINS.len() > 30, "expected the full bundled set");
        for t in theme::BUILTINS {
            let (y, r) = (yellow_of(t), red_of(t));
            let a = mix(y, r, 0.25);
            for (ch, yc, rc, ac) in [
                ('r', y.r, r.r, a.r),
                ('g', y.g, r.g, a.g),
                ('b', y.b, r.b, a.b),
            ] {
                let (lo, hi) = if yc <= rc { (yc, rc) } else { (rc, yc) };
                assert!(
                    ac >= lo - 1e-6 && ac <= hi + 1e-6,
                    "theme '{}': amber {ch} {ac} not in [{lo},{hi}]",
                    t.name
                );
                assert!(
                    (ac - yc).abs() <= (ac - rc).abs() + 1e-6,
                    "theme '{}': amber {ch} {ac} is nearer red {rc} than yellow {yc}",
                    t.name
                );
                let expected = yc + (rc - yc) * 0.25;
                assert!(
                    (ac - expected).abs() < 1e-6,
                    "theme '{}': amber {ch} {ac} != mix(yellow,red,0.25) = {expected}",
                    t.name
                );
            }
        }
        let (y, r, a) = theme::with_current(|t| (ic(t.yellow), ic(t.red), amber_rgba()));
        let want = mix(y, r, 0.25);
        assert!((a.r - want.r).abs() < 1e-6 && (a.g - want.g).abs() < 1e-6);
    }

    /// Legacy per-terminal surface helpers retain their bundled-theme behavior.
    #[test]
    fn terminal_surface_helpers_get_progressively_darker() {
        // Reads the live accessors below, so it must serialize against the tests
        // that swap the active theme (pre-existing race; the lock is the file's
        // established guard).
        let _lock = ACTIVE_THEME_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert!(theme::BUILTINS.len() > 30, "expected the full bundled set");
        for t in theme::BUILTINS {
            let (strip, rail, bg) = (
                lum_rgba(bg_strip_of(t)),
                lum_rgba(bg_rail_of(t)),
                lum_rgba(bg_of(t)),
            );
            assert!(
                strip < rail,
                "theme '{}': BG_STRIP luminance {strip} is not darker than BG_RAIL {rail}",
                t.name
            );
            assert!(
                rail < bg,
                "theme '{}': BG_RAIL luminance {rail} is not darker than BG {bg}",
                t.name
            );
        }
    }

    fn rgb_bytes(color: Hsla) -> [u8; 3] {
        let color: Rgba = color.into();
        [color.r, color.g, color.b].map(|channel| (channel * 255.0).round() as u8)
    }

    #[test]
    fn grove_defaults_preserve_reference_and_catalog_neutrals_follow_theme() {
        let _lock = ACTIVE_THEME_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _restore = ActiveThemeGuard::capture();
        for (id, expected) in [
            (
                "grove-dark",
                [
                    0x111111, 0x171716, 0x111111, 0x232327, 0xf7f7f8, 0xaaaab2, 0x707078, 0x34343a,
                    0x515158,
                ],
            ),
            (
                "grove-light",
                [
                    0xffffff, 0xf7f7f8, 0xf7f7f8, 0xededee, 0x141416, 0x66666d, 0x707078, 0xdedee0,
                    0xc3c3c7,
                ],
            ),
        ] {
            theme::set_by_name(id);
            assert_eq!(
                [
                    BG(),
                    BG_RAIL(),
                    BG_STRIP(),
                    BG_HOVER(),
                    FG(),
                    FG_DIM(),
                    FG_MUTE(),
                    BORDER(),
                    BORDER_STRONG()
                ]
                .map(rgb_bytes),
                expected.map(|rgb| rgb_bytes(gpui::rgb(rgb).into()))
            );
        }
        for item in grove_core::app_theme::CATALOG {
            theme::set_by_name(item.id);
            assert_eq!(is_dark(), item.kind == theme::ThemeKind::Dark);
            assert_ne!(BG(), FIELD_FILL(), "{} surface step", item.label);
            assert_eq!(BG_HOVER(), MENU_HOVER());
            assert_eq!(DIFF_ADD_BG(), alpha(GREEN(), 0.12));
            assert_eq!(DIFF_DEL_BG(), alpha(RED(), 0.12));
            if !item.id.starts_with("grove-") {
                assert_eq!(rgb_bytes(BG()), rgb_bytes(ic(item.terminal().bg).into()));
                for foreground in [
                    FG(),
                    FG_DIM(),
                    FG_MUTE(),
                    BLUE(),
                    GREEN(),
                    AMBER(),
                    FORM_ERROR(),
                ] {
                    for background in [BG(), FIELD_FILL(), BG_HOVER()] {
                        assert!(
                            contrast(foreground.into(), background.into()) >= 4.49,
                            "{} unreadable role",
                            item.label
                        );
                    }
                }
                let highlight = highlight_theme();
                assert_eq!(highlight.style.editor_background, Some(BG()));
                assert_eq!(highlight.style.editor_foreground, Some(FG()));
            }
        }
    }

    #[test]
    fn status_foregrounds_are_readable_on_neutral_and_selected_surfaces() {
        for item in grove_core::app_theme::CATALOG {
            let palette = item.terminal();
            let chrome = ResolvedChrome::from_theme(&palette).resolved();
            for role in [
                ChromeRole::StatusInfo,
                ChromeRole::StatusSuccess,
                ChromeRole::StatusWarning,
                ChromeRole::StatusError,
                ChromeRole::StatusNeutral,
            ] {
                let foreground: Rgba = chrome.color(role).into();
                for background in chrome.status_surfaces() {
                    assert!(
                        contrast(foreground, background) >= 4.49,
                        "{} status foreground contrast {}",
                        item.label,
                        contrast(foreground, background)
                    );
                }
            }
            // The foreground resolver must not alter existing accent swatches.
            let uncached = ResolvedChrome::from_theme(&palette);
            assert_eq!(
                chrome.color(ChromeRole::Success),
                uncached.color(ChromeRole::Success)
            );
        }
    }

    /// PANEL_SHADOW's alpha and geometry (Y/BLUR) must both be strictly larger on dark, or a light panel inherits a dark-theme shadow.
    #[test]
    fn panel_shadow_is_heavier_in_dark_themes_than_light() {
        use crate::views::tokens::{
            PANEL_SHADOW_BLUR, PANEL_SHADOW_BLUR_LIGHT, PANEL_SHADOW_Y, PANEL_SHADOW_Y_LIGHT,
        };
        assert!(theme::BUILTINS.len() > 30, "expected the full bundled set");
        // black_box defeats constant folding, so clippy's assertions_on_constants doesn't flag this intentional comparison.
        let (y, y_light) = (
            std::hint::black_box(PANEL_SHADOW_Y),
            std::hint::black_box(PANEL_SHADOW_Y_LIGHT),
        );
        assert!(
            y > y_light,
            "dark-theme shadow offset must exceed the light-theme offset"
        );
        let (blur, blur_light) = (
            std::hint::black_box(PANEL_SHADOW_BLUR),
            std::hint::black_box(PANEL_SHADOW_BLUR_LIGHT),
        );
        assert!(
            blur > blur_light,
            "dark-theme shadow blur must exceed the light-theme blur"
        );
        let dark_alpha: f32 = alpha_rgba(BLACK, 0.35).a;
        let light_alpha: f32 = alpha_rgba(BLACK, 0.18).a;
        assert!(
            dark_alpha > light_alpha,
            "dark-theme shadow alpha {dark_alpha} must exceed light-theme alpha {light_alpha}"
        );
        let _lock = ACTIVE_THEME_TEST_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _guard = ActiveThemeGuard::capture();

        let (mut saw_dark, mut saw_light) = (0u32, 0u32);
        for t in theme::BUILTINS {
            let want = if is_dark_of(t) { 0.35 } else { 0.18 };
            let expected: Rgba = alpha_rgba(BLACK, want);

            theme::set(t.clone());
            let live: Rgba = PANEL_SHADOW().into();

            assert!(
                (live.a - want).abs() < 1e-6,
                "theme '{}': PANEL_SHADOW alpha {} != expected {want}",
                t.name,
                live.a
            );
            assert!(
                (live.a - expected.a).abs() < 1e-6,
                "theme '{}': PANEL_SHADOW alpha {} disagrees with independent derivation {}",
                t.name,
                live.a,
                expected.a
            );
            if !is_dark_of(t) {
                assert!(
                    (live.a - 0.35).abs() > 1e-6,
                    "theme '{}': light theme still wears the dark-theme literal 0.35",
                    t.name
                );
                saw_light += 1;
            } else {
                saw_dark += 1;
            }
        }
        assert!(saw_dark > 0, "no dark theme was exercised");
        assert!(saw_light > 0, "no light theme was exercised");
    }

    #[test]
    fn follow_system_resolution_picks_by_appearance() {
        let s = ThemeState::new(true, "tokyonight-storm".into(), "tokyonight-day".into());
        assert_eq!(
            s.resolve_system_theme_name(WindowAppearance::Dark),
            "tokyonight-storm"
        );
        assert_eq!(
            s.resolve_system_theme_name(WindowAppearance::VibrantDark),
            "tokyonight-storm"
        );
        assert_eq!(
            s.resolve_system_theme_name(WindowAppearance::Light),
            "tokyonight-day"
        );
        assert_eq!(
            s.resolve_system_theme_name(WindowAppearance::VibrantLight),
            "tokyonight-day"
        );
    }
}
