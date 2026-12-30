//! Rasterize the shared vector layers once per solar minute. Motion only
//! changes sprite position, opacity and frame selection, never the atlas.
use super::Moment;
use gpui::{div, img, prelude::*, relative, AnyElement, App, Hsla, RenderImage};
use resvg::{tiny_skia, usvg};
use std::{collections::HashMap, f32::consts::TAU, sync::Arc};

const WIDTH: f32 = 760.;
const HEIGHT: f32 = 172.;
const CANVAS_HEIGHT: f32 = HEIGHT + 38.;
const BLEED: f32 = 130.;
const CANVAS: f32 = WIDTH + 2. * BLEED;
const SCALE: f32 = 2.;
const WIND_FRAMES: usize = 16;
const SVG: &str = include_str!("../../../assets/campfire/scene.svg");

struct Sprite {
    image: Arc<RenderImage>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}
impl Sprite {
    fn raster(node: &usvg::Node) -> Option<Self> {
        Self::raster_in(node, node.abs_layer_bounding_box()?)
    }

    fn raster_in(node: &usvg::Node, b: tiny_skia::NonZeroRect) -> Option<Self> {
        // render_node subtracts the current content bounds. Offset that translation
        // so every pose uses the same scene origin, even as the outer tips move.
        let content = node.abs_layer_bounding_box()?;
        let (w, h) = (
            (b.width() * SCALE).ceil() as u32,
            (b.height() * SCALE).ceil() as u32,
        );
        let mut bitmap = tiny_skia::Pixmap::new(w, h)?;
        resvg::render_node(
            node,
            tiny_skia::Transform::from_scale(SCALE, SCALE)
                .pre_translate(content.x() - b.x(), content.y() - b.y()),
            &mut bitmap.as_mut(),
        )?;
        let mut pixels = image::RgbaImage::new(w, h);
        for (pixel, color) in pixels.pixels_mut().zip(bitmap.pixels()) {
            let c = color.demultiply();
            *pixel = image::Rgba([c.blue(), c.green(), c.red(), c.alpha()]);
        }
        let image = Arc::new(RenderImage::new(vec![image::Frame::new(pixels)]));
        Some(Self {
            image,
            x: b.x(),
            y: b.y(),
            w: b.width(),
            h: b.height(),
        })
    }
}
const LAYERS: &[&str] = &[
    "sky",
    "mist",
    "cloudbank",
    "stars",
    "solarHalo",
    "rays",
    "disk",
    "bands",
    "lunarHalo",
    "lunarDisk",
    "bird0",
    "bird1",
    "bird2",
    "owl0",
    "owl1",
    "owl2",
    "bat0",
    "bat1",
    "bat2",
    "beam",
    "aura",
    "saucer",
    "portholes",
];
pub(super) struct Artwork {
    layers: HashMap<&'static str, Sprite>,
    forest: Vec<Sprite>,
    worker: Vec<Sprite>,
}

fn css(c: Hsla) -> String {
    format!("#{:06x}", u32::from(c.to_rgb()) >> 8)
}

/// The shared transparent sprite sheet has ten columns. Keep its frames across
/// solar updates and crop at the input seam, seven pixels above the cell edge.
fn worker_frames() -> Vec<Sprite> {
    let Ok(atlas) = image::load_from_memory(include_bytes!("../../../assets/campfire/worker.png"))
    else {
        return Vec::new();
    };
    let mut pixels = atlas.into_rgba8();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    (0..80)
        .map(|i| {
            let frame =
                image::imageops::crop_imm(&pixels, i % 10 * 184, i / 10 * 86, 184, 77).to_image();
            Sprite {
                image: Arc::new(RenderImage::new(vec![image::Frame::new(frame)])),
                x: 302.,
                y: 5.,
                w: 184.,
                h: 77.,
            }
        })
        .collect()
}

// A horizontal shear displaces each row in proportion to its distance from
// the root. Keep the same traveling wind and four-second cycle in campfire.js.
fn wind(x: f32, phase: f32) -> f32 {
    0.07 * (phase - x * 0.014).sin() + 0.025 * (2. * phase - x * 0.027).sin()
}

fn sway(source: &str, phase: f32) -> String {
    let mut out = String::with_capacity(source.len());
    for line in source.lines() {
        if let Some(tree) = line.split_once("data-x=\"").map(|(_, s)| s) {
            let number = |s: &str| s.split('"').next()?.parse::<f32>().ok();
            if let (Some(x), Some(b)) = (
                number(tree),
                tree.split_once("data-base=\"").and_then(|(_, s)| number(s)),
            ) {
                let shear = wind(x, phase);
                out.push_str(&line.replace(
                    "<path class=\"pine\"",
                    &format!(
                        r#"<path transform="matrix(1 0 {shear} 1 {} 0)""#,
                        -shear * b
                    ),
                ));
                continue;
            }
        }
        out.push_str(line);
    }
    out
}

impl Artwork {
    pub(super) fn new(moment: &Moment) -> Self {
        let mut art = Self {
            layers: HashMap::new(),
            forest: Vec::new(),
            worker: worker_frames(),
        };
        art.paint(moment);
        art
    }
    fn paint(&mut self, moment: &Moment) {
        let s = moment.sky;
        let p = moment.colors;
        let curve = 1. - 2. * s.fraction;
        let side = if s.waxing == (s.latitude >= 0.) {
            1
        } else {
            -1
        };
        let lit = format!(
            r#"id="lit" transform="scale({side} 1)" d="M0 -18 A18 18 0 0 1 0 18 A{} 18 0 0 {} 0 -18Z""#,
            (18. * curve.abs()).max(0.001),
            u8::from(curve < 0.)
        );
        // usvg drops unused definitions and hidden groups. Extract these as
        // individual sprites instead of painting the browser's live SVG tree.
        // Native layers use the original coordinates. The browser's outer
        // viewBox translation is already included in the native layout.
        let mut source = SVG
            .replace("viewBox=\"-130 -90", "viewBox=\"0 0")
            .replace(r#"id="lit""#, &lit)
            .replace(r#" display="none""#, "")
            .replace("<defs id=\"wildlife\">", "<g>")
            .replace("</defs>\n<g id=\"flight\"", "</g>\n<g id=\"flight\"")
            .replace(" opacity=\".54\"", "")
            .replace(" opacity=\".42\"", "");
        for (key, color) in [
            ("#864739", p.forest[0]),
            ("#502e2b", p.forest[1]),
            ("#2e2121", p.forest[2]),
            ("#ffdc96", p.disk),
            ("#ff704a", p.sunlight),
        ] {
            source = source.replace(key, &css(color));
        }
        for (i, color) in p.glow.iter().enumerate() {
            source = source.replace(&format!("#00000{i}"), &css(*color));
        }
        let (x, y) = if s.sun_altitude >= 0. {
            sun(s)
        } else {
            moon(s)
        };
        for (i, old) in [490, 484, 495].iter().enumerate() {
            let id = i + 3;
            source = source.replace(
                &format!("id=\"light{id}\" cx=\"{old}\""),
                &format!("id=\"light{id}\" cx=\"{x}\""),
            );
        }
        source = source.replace("cy=\"17\" rx=\"105\"", &format!("cy=\"{y}\" rx=\"105\""));
        let options = usvg::Options::default();
        match usvg::Tree::from_str(&source, &options) {
            Err(err) => tracing::error!("Invalid bundled Home scene: {err}"),
            Ok(tree) => {
                for &id in LAYERS {
                    if let Some(sprite) = tree.node_by_id(id).and_then(Sprite::raster) {
                        self.layers.insert(id, sprite);
                    }
                }
            }
        }
        if let Some((head, forest)) = source.split_once("<g id=\"forest\"") {
            let defs = head.split_once("</defs>").map_or("", |(defs, _)| defs);
            // Match the fixed groveDepth mask in scene.svg.
            let Some(bounds) = tiny_skia::NonZeroRect::from_xywh(0., -60., WIDTH, 145.) else {
                return;
            };
            for i in 0..WIND_FRAMES {
                let xml = format!(
                    "{defs}</defs><g id=\"forest\"{}",
                    sway(forest, TAU * i as f32 / WIND_FRAMES as f32)
                );
                if let Ok(tree) = usvg::Tree::from_str(&xml, &options) {
                    if let Some(sp) = tree
                        .node_by_id("forest")
                        .and_then(|node| Sprite::raster_in(node, bounds))
                    {
                        self.forest.push(sp);
                    }
                }
            }
        }
    }

    pub(super) fn refresh(&mut self, moment: &Moment, cx: &mut App) {
        self.release_sky(cx);
        self.paint(moment);
    }
    fn release_sky(&mut self, cx: &mut App) {
        for sp in self
            .layers
            .drain()
            .map(|(_, sp)| sp)
            .chain(self.forest.drain(..))
        {
            cx.drop_image(sp.image, None);
        }
    }
    pub(super) fn release(&mut self, cx: &mut App) {
        self.release_sky(cx);
        for sp in self.worker.drain(..) {
            cx.drop_image(sp.image, None);
        }
    }

    pub(super) fn draw(
        &self,
        moment: &Moment,
        t: f32,
        flights: Option<&mut super::flight::Flights>,
    ) -> AnyElement {
        let sky = moment.sky;
        let p = moment.colors;
        let alt = sky.sun_altitude as f32;
        let mut layers = Vec::with_capacity(19);
        let mut place = |sp: &Sprite, x: f32, y: f32, scale: f32, alpha: f32| {
            if alpha > 0. {
                layers.push(
                    img(sp.image.clone())
                        .absolute()
                        .left(relative((BLEED + x + sp.x * scale) / CANVAS))
                        .top(relative((90. + y + sp.y * scale) / CANVAS_HEIGHT))
                        .w(relative(sp.w * scale / CANVAS))
                        .h(relative(sp.h * scale / CANVAS_HEIGHT))
                        .opacity(alpha.min(1.)),
                );
            }
        };
        let mut add = |id: &str, x: f32, y: f32, scale: f32, alpha: f32| {
            if let Some(sp) = self.layers.get(id) {
                place(sp, x, y, scale, alpha);
            }
        };
        let wave = |period: f32| 0.5 - 0.5 * (TAU * t / period).cos();
        let drift = 10. * wave(16.) - 5.;
        add("sky", 0., 0., 1., 1.);
        add("mist", drift, 0., 1., 1.);
        add("cloudbank", -drift, 14., 1., 0.02 + 0.10 * p.daylight);
        add("stars", 0., 0., 1., p.stars * (0.72 + 0.28 * wave(8.)));
        let unit = |n: f32| n.clamp(0., 1.);
        let (sx, sy) = sun(sky);
        let scale = 0.46;
        let (x, y) = (sx - 380. * scale, sy - 78. * scale);
        let light = unit((alt + 1.) / 1.5);
        add("solarHalo", x, y, scale, light * (0.42 + 0.35 * wave(8.)));
        add("rays", x, y, scale, light * p.daylight * 0.65);
        add("disk", x, y, scale, light);
        add("bands", x, y, scale, light * unit(1. - alt / 12.));
        let moonlight = unit((sky.moon_altitude as f32 + 0.3) / 4.) * unit((7. - alt) / 10.);
        let (mx, my) = moon(sky);
        add(
            "lunarHalo",
            mx,
            my,
            0.87,
            moonlight * sky.fraction.sqrt() as f32 * (0.32 + 0.27 * wave(16.)),
        );
        add("lunarDisk", mx, my, 0.87, moonlight);
        if let Some(flights) = flights {
            flights.draw(t, sky.local_minute, &mut add);
        }
        if !self.forest.is_empty() {
            place(
                &self.forest[(t * WIND_FRAMES as f32 / 4.) as usize % self.forest.len()],
                0.,
                0.,
                1.,
                1.,
            );
        }
        if let Some(sp) = self.worker.get((t * 20.) as usize % 80) {
            place(sp, 0., 0., 1., 1.);
        }
        div()
            .id("campfire-landscape")
            .debug_selector(|| "campfire-landscape".into())
            .relative()
            .w_full()
            .aspect_ratio(WIDTH / HEIGHT)
            .flex_shrink_0()
            .child(
                div()
                    .absolute()
                    .left(relative(-BLEED / WIDTH))
                    .w(relative(CANVAS / WIDTH))
                    .top_0()
                    .h(relative(CANVAS_HEIGHT / HEIGHT))
                    .overflow_hidden()
                    .children(layers),
            )
            .into_any_element()
    }
}
fn sun(s: super::sky::Sky) -> (f32, f32) {
    (
        380. + 231. * s.progress as f32,
        60. - 84. * (s.sun_altitude as f32 / 35.).clamp(0., 1.),
    )
}
fn moon(s: super::sky::Sky) -> (f32, f32) {
    (
        120. + 490. * s.moon_azimuth as f32 / 360.,
        51. - 76. * (s.moon_altitude as f32 / 48.).clamp(0., 1.),
    )
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_animation_layer_has_visible_pixels() {
        let sky = super::super::sky::at(1798576200, "Asia/Kolkata", 330);
        let artwork = Artwork::new(&Moment {
            minute: 0,
            sky,
            colors: crate::theme::campfire::palette(sky.sun_altitude as f32, sky.rising),
        });
        assert_eq!(artwork.worker.len(), 80);
        assert_eq!(artwork.forest.len(), WIND_FRAMES);
        let vertical_extent = |pose: &Sprite| {
            let pixels = pose.image.as_bytes(0).unwrap();
            let row_bytes = (pose.w * SCALE) as usize * 4;
            let visible = |row: &[u8]| row.chunks_exact(4).any(|p| p[3] > 0);
            let rows = pixels.chunks_exact(row_bytes);
            (rows.clone().position(visible), rows.rev().position(visible))
        };
        let extent = vertical_extent(&artwork.forest[0]);
        assert!(extent.0.is_some());
        for pose in &artwork.forest {
            assert_eq!(vertical_extent(pose), extent);
            assert_eq!((pose.x, pose.y, pose.w, pose.h), (0., -60., WIDTH, 145.));
        }
        assert_ne!(
            artwork.forest[0].image.as_bytes(0),
            artwork.forest[WIND_FRAMES / 4].image.as_bytes(0)
        );
        assert_ne!(
            artwork.worker[0].image.as_bytes(0),
            artwork.worker[5].image.as_bytes(0)
        );
        for id in LAYERS {
            let layer = artwork
                .layers
                .get(id)
                .unwrap_or_else(|| panic!("missing layer {id}"));
            let pixels = layer.image.as_bytes(0).unwrap();
            assert!(
                pixels.as_chunks::<4>().0.iter().any(|p| p[3] > 0),
                "empty layer {id}"
            );
        }
    }
}
