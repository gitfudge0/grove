//! Rasterize the shared vector layers once per solar minute. Motion only
//! changes sprite position, opacity and flame selection, never the atlas.
use super::Moment;
use gpui::{div, img, prelude::*, relative, AnyElement, App, Hsla, RenderImage};
use resvg::{tiny_skia, usvg};
use std::{collections::HashMap, f32::consts::TAU, sync::Arc};

const WIDTH: f32 = 760.;
const HEIGHT: f32 = 82.;
const SCALE: f32 = 2.;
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
        let b = node.abs_layer_bounding_box()?;
        let (w, h) = (
            (b.width() * SCALE).ceil() as u32,
            (b.height() * SCALE).ceil() as u32,
        );
        let mut bitmap = tiny_skia::Pixmap::new(w, h)?;
        resvg::render_node(
            node,
            tiny_skia::Transform::from_scale(SCALE, SCALE),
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
pub(super) struct Artwork(HashMap<&'static str, Sprite>);
const LAYERS: &[&str] = &[
    "mist",
    "cloudbank",
    "stars",
    "solarHalo",
    "rays",
    "disk",
    "bands",
    "lunarHalo",
    "lunarDisk",
    "forest",
    "firelight",
    "logs",
    "ember",
    "flame0",
    "flame1",
    "flame2",
    "flame3",
    "flame4",
    "flame5",
    "flame6",
    "flame7",
];

fn css(c: Hsla) -> String {
    format!("#{:06x}", u32::from(c.to_rgb()) >> 8)
}

impl Artwork {
    pub(super) fn new(moment: &Moment) -> Self {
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
        // render_node applies the node's own transform, not its parent's.
        // The native flame sprites are positioned explicitly in draw().
        let mut source = SVG
            .replace(r#"transform="translate(560 73)""#, "")
            .replace(r#"id="lit""#, &lit);
        for (key, color) in [
            ("#864739", p.far),
            ("#502e2b", p.mid),
            ("#2e2121", p.near),
            ("#ffdc96", p.disk),
            ("#ff704a", p.sunlight),
        ] {
            source = source.replace(key, &css(color));
        }
        // Opacity for these two layers is animated by the native leaf.
        source = source
            .replace("opacity=\".54\"", "")
            .replace("opacity=\".42\"", "");
        let mut layers = HashMap::new();
        if let Ok(tree) = usvg::Tree::from_str(&source, &usvg::Options::default()) {
            for &id in LAYERS {
                if let Some(sprite) = tree.node_by_id(id).and_then(Sprite::raster) {
                    layers.insert(id, sprite);
                }
            }
        }
        Self(layers)
    }
    pub(super) fn release(&mut self, cx: &mut App) {
        for (_, sprite) in self.0.drain() {
            cx.drop_image(sprite.image, None);
        }
    }

    pub(super) fn draw(&self, moment: &Moment, t: f32) -> AnyElement {
        let sky = moment.sky;
        let p = moment.colors;
        let alt = sky.sun_altitude as f32;
        let extra = (55. * p.daylight).round();
        let height = HEIGHT + extra;
        let mut layers = Vec::with_capacity(24);
        let mut add = |id: &str, x: f32, y: f32, scale: f32, alpha: f32| {
            if alpha <= 0. {
                return;
            }
            let Some(sp) = self.0.get(id) else { return };
            layers.push(
                img(sp.image.clone())
                    .absolute()
                    .left(relative((x + sp.x * scale) / WIDTH))
                    .top(relative((y + extra + sp.y * scale) / height))
                    .w(relative(sp.w * scale / WIDTH))
                    .h(relative(sp.h * scale / height))
                    .opacity(alpha.min(1.)),
            );
        };
        let wave = |period: f32| 0.5 - 0.5 * (TAU * t / period).cos();
        let drift = 10. * wave(16.) - 5.;
        add("mist", drift, 0., 1., 1.);
        add("cloudbank", -drift, 0., 1., p.daylight);
        add("stars", 0., 0., 1., p.stars * (0.72 + 0.28 * wave(8.)));
        let unit = |n: f32| n.clamp(0., 1.);
        let sun = unit((alt + 1.) / 1.5);
        if sun > 0. {
            let scale = 1. - 0.43 * unit(alt / 23.);
            let x = 380. + (112. + 78. * p.daylight) * sky.progress as f32 - 380. * scale;
            let y = 76. - 48. * unit(alt / 16.) - 38. * unit(alt / 35.) - 78. * scale;
            add("solarHalo", x, y, scale, sun * (0.42 + 0.35 * wave(8.)));
            add("rays", x, y, scale, sun * p.daylight);
            add("disk", x, y, scale, sun);
            add("bands", x, y, scale, sun * unit(1. - alt / 12.));
        }
        let moon = unit((sky.moon_altitude as f32 + 0.3) / 4.) * unit((7. - alt) / 10.);
        let mx = 120. + 490. * sky.moon_azimuth as f32 / 360.;
        let my = 69. - 40. * unit(sky.moon_altitude as f32 / 48.);
        add(
            "lunarHalo",
            mx,
            my,
            1.,
            moon * sky.fraction.sqrt() as f32 * (0.32 + 0.27 * wave(16.)),
        );
        add("lunarDisk", mx, my, 1., moon);
        add("forest", 0., 0., 1., 1.);
        let fire = 1. - unit(alt / 9.);
        if fire > 0. {
            add("firelight", 560., 73., 1., fire * (0.53 + 0.16 * wave(1.6)));
            add(
                &format!("flame{}", (t * 10.) as usize % 8),
                560.,
                73.,
                1.,
                fire,
            );
            add("logs", 560., 73., 1., fire);
            for i in 0..11 {
                let phase = ((t + i as f32 * 0.37) / 4.).fract();
                let x = 560. + (i * 7 % 20) as f32 + phase * (i * 9 % 25 + 1) as f32;
                add(
                    "ember",
                    x,
                    73. - 49. * phase,
                    1.,
                    fire * 0.62 * (phase * std::f32::consts::PI).sin(),
                );
            }
        }
        div()
            .id("campfire-landscape")
            .debug_selector(|| "campfire-landscape".into())
            .relative()
            .overflow_hidden()
            .w_full()
            .aspect_ratio(WIDTH / height)
            .flex_shrink_0()
            .children(layers)
            .into_any_element()
    }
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
        for id in LAYERS {
            let layer = artwork
                .0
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
