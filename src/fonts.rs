//! Font registration, the grid's cell metrics, and the startup metric assertion that is this phase's exit gate.

use gpui::{px, AssetSource as _, SharedString, TextRun};

use crate::assets::Assets;

/// Must stay aligned with the bundled JetBrains Mono font at 12.5pt or the cursor drifts across long rows.
pub const CELL_W: f32 = 7.5; // measured advance at FONT_SIZE; == FONT_SIZE * 0.6
/// A GROVE constant, NOT a font metric — never use `window.line_height()` or `window.rem_size()` for the grid.
pub const CELL_H: f32 = 17.0;
pub const FONT_SIZE: f32 = 12.5;
/// `fc-scan` and gpui's `all_font_names()` agree on this spelling.
pub const MONO_FAMILY: &str = "JetBrains Mono";
pub const UI_FAMILY: &str = "DM Sans";

/// The registered font faces are also the reference renderer's face authority.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FontFace {
    pub path: &'static str,
    pub family: &'static str,
    pub weight: u16,
    pub style: &'static str,
}
pub(crate) const FONT_FACES: [FontFace; 10] = [
    FontFace {
        path: "fonts/JetBrainsMono-Regular.ttf",
        family: MONO_FAMILY,
        weight: 400,
        style: "normal",
    },
    FontFace {
        path: "fonts/JetBrainsMono-Bold.ttf",
        family: MONO_FAMILY,
        weight: 700,
        style: "normal",
    },
    FontFace {
        path: "fonts/JetBrainsMono-Medium.ttf",
        family: MONO_FAMILY,
        weight: 500,
        style: "normal",
    },
    FontFace {
        path: "fonts/JetBrainsMono-SemiBold.ttf",
        family: MONO_FAMILY,
        weight: 600,
        style: "normal",
    },
    FontFace {
        path: "fonts/JetBrainsMono-Italic.ttf",
        family: MONO_FAMILY,
        weight: 400,
        style: "italic",
    },
    FontFace {
        path: "fonts/JetBrainsMono-BoldItalic.ttf",
        family: MONO_FAMILY,
        weight: 700,
        style: "italic",
    },
    FontFace {
        path: "fonts/DMSans-Regular.ttf",
        family: UI_FAMILY,
        weight: 400,
        style: "normal",
    },
    FontFace {
        path: "fonts/DMSans-Medium.ttf",
        family: UI_FAMILY,
        weight: 500,
        style: "normal",
    },
    FontFace {
        path: "fonts/DMSans-SemiBold.ttf",
        family: UI_FAMILY,
        weight: 600,
        style: "normal",
    },
    FontFace {
        path: "fonts/DMSans-Bold.ttf",
        family: UI_FAMILY,
        weight: 700,
        style: "normal",
    },
];

/// A genuinely wrong font/size is off by >= 0.3px per cell; float noise from shaping is ~5e-7.
pub const CELL_W_EPSILON: f32 = 0.001;

pub fn metric_ok(measured: f32) -> bool {
    (measured - CELL_W).abs() < CELL_W_EPSILON
}

#[derive(Debug)]
pub enum MetricError {
    Registration(String),
    /// A required family is absent, so any measurement would come from a fallback font.
    MissingFamily {
        family: &'static str,
        available: Vec<String>,
    },
    WrongAdvance {
        expected: f32,
        measured: f32,
    },
}

impl std::fmt::Display for MetricError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Registration(e) => write!(f, "font registration failed: {e}"),
            Self::MissingFamily { family, available } => {
                write!(
                    f,
                    "font family {family:?} not registered; available: {available:?}"
                )
            }
            Self::WrongAdvance { expected, measured } => write!(
                f,
                "mono cell advance is {measured} px at {FONT_SIZE}pt, expected {expected} px"
            ),
        }
    }
}

/// Must run before the window opens, using the same `Assets` handed to `with_assets`.
pub fn register(cx: &mut gpui::App) -> Result<(), MetricError> {
    let mut bytes = Vec::with_capacity(FONT_FACES.len());
    for face in FONT_FACES {
        let path = face.path;
        match Assets.load(path) {
            Ok(Some(b)) => bytes.push(b),
            Ok(None) => {
                return Err(MetricError::Registration(format!(
                    "{path} ({} {} {}) not bundled",
                    face.family, face.weight, face.style
                )))
            }
            Err(e) => {
                return Err(MetricError::Registration(format!(
                    "{path} ({} {} {}): {e}",
                    face.family, face.weight, face.style
                )))
            }
        }
    }
    cx.text_system()
        .add_fonts(bytes)
        .map_err(|e| MetricError::Registration(e.to_string()))
}

/// Checks the bundled font advance at runtime because GPUI shaping needs a live `App`.
pub fn assert_cell_metrics(cx: &mut gpui::App) -> Result<f32, MetricError> {
    for family in [MONO_FAMILY, UI_FAMILY] {
        let id = cx.text_system().resolve_font(&gpui::font(family));
        if cx
            .text_system()
            .get_font_for_id(id)
            .is_none_or(|font| font.family.as_ref() != family)
        {
            return Err(MetricError::MissingFamily {
                family,
                available: cx.text_system().all_font_names(),
            });
        }
    }

    let text = SharedString::from("M");
    let run = TextRun {
        len: text.len(),
        font: gpui::font(MONO_FAMILY),
        color: gpui::hsla(0., 0., 1., 1.),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    // Constructs a `WindowTextSystem` over the app's shared one, since no window exists yet but the shaping path must match.
    let shaper = gpui::WindowTextSystem::new(cx.text_system().clone());
    let measured = f32::from(shaper.shape_line(text, px(FONT_SIZE), &[run], None).width());

    if metric_ok(measured) {
        Ok(measured)
    } else {
        Err(MetricError::WrongAdvance {
            expected: CELL_W,
            measured,
        })
    }
}

/// A subtly-misaligned grid is worse than a refused start, and there is no UI yet to report into.
pub fn register_and_assert_or_exit(cx: &mut gpui::App) -> f32 {
    let result = register(cx).and_then(|()| assert_cell_metrics(cx));
    match result {
        Ok(measured) => measured,
        Err(e) => {
            tracing::error!("grove-gpui: cell metric assertion failed: {e}");
            eprintln!("grove-gpui: cell metric assertion failed: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_ui_faces_have_distinct_static_identities() {
        use rustybuzz::ttf_parser::{name_id, Face, Tag};

        for spec in FONT_FACES.iter().filter(|face| face.family == UI_FAMILY) {
            let data = Assets.load(spec.path).unwrap().unwrap();
            let face = Face::parse(&data, 0).unwrap();
            let name = |id| {
                face.names()
                    .into_iter()
                    .filter(|n| n.name_id == id)
                    .find_map(|n| n.to_string())
                    .unwrap()
            };
            let stem = std::path::Path::new(spec.path).file_stem().unwrap();
            assert_eq!(name(name_id::TYPOGRAPHIC_FAMILY), UI_FAMILY);
            assert_eq!(name(name_id::POST_SCRIPT_NAME), stem.to_str().unwrap());
            assert_eq!(face.weight().to_number(), spec.weight);
            assert_eq!(face.is_bold(), spec.weight == 700);
            // The inherited optical-size axis made DirectWrite register
            // these static instances as "DM Sans 14pt" instead of UI_FAMILY.
            assert!(face.raw_face().table(Tag::from_bytes(b"STAT")).is_none());
        }
    }

    #[test]
    fn exact_value_is_ok() {
        assert!(metric_ok(7.5));
    }

    #[test]
    fn spike_measured_value_is_ok() {
        assert!(metric_ok(7.500_000_5));
    }

    #[test]
    fn twelve_point_advance_is_rejected() {
        assert!(!metric_ok(7.2));
    }

    #[test]
    fn thirteen_point_advance_is_rejected() {
        assert!(!metric_ok(7.8));
    }

    #[test]
    fn missing_font_is_rejected() {
        assert!(!metric_ok(0.0));
    }
}
