//! Home scenery is independent of provider/session chrome. Mix in sRGB like the web scene.
use super::mix;
use gpui::{rgb, Hsla, Rgba};

#[derive(Clone, Copy)]
pub(crate) struct Palette {
    pub accent: Hsla,
    pub panel: Hsla,
    pub base: Hsla,
    pub rim: Hsla,
    pub far: Hsla,
    pub mid: Hsla,
    pub near: Hsla,
    pub disk: Hsla,
    pub sunlight: Hsla,
    pub title: Hsla,
    pub emphasis: Hsla,
    pub top: Hsla,
    pub bottom: Hsla,
    pub stars: f32,
    pub daylight: f32,
}

// Accent, surroundings, horizon, editor, rim, forest (back to front), sun.
const DAWN: [u32; 9] = [
    0xffc3bd, 0x201b2c, 0x714359, 0x30232f, 0xc27879, 0x99596b, 0x63394f, 0x382737, 0xffe6bc,
];
const MORNING: [u32; 9] = [
    0xa1ebdb, 0x112526, 0x3d7676, 0x1b3433, 0x69b7ac, 0x447977, 0x295153, 0x1a3438, 0xfff3ad,
];
const DAY: [u32; 9] = [
    0xa0dbff, 0x0e1c29, 0x306589, 0x1b2e3b, 0x5094bc, 0x386b86, 0x244559, 0x142e40, 0xfffde4,
];
const SUNSET: [u32; 9] = [
    0xffac74, 0x171313, 0x603026, 0x28201c, 0xd17a4a, 0x904a37, 0x552d28, 0x30201f, 0xffde87,
];
const DUSK: [u32; 9] = [
    0xcfb4ff, 0x161421, 0x4c3862, 0x292337, 0x8559a0, 0x664777, 0x412c55, 0x271e38, 0xffd6a4,
];
const NIGHT: [u32; 9] = [
    0xaebdff, 0x0c1020, 0x242d57, 0x1b2136, 0x485988, 0x37446a, 0x232d50, 0x141c35, 0xfffeea,
];

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

pub(crate) fn palette(alt: f32, rising: bool) -> Palette {
    let ramp = if rising {
        [
            (-12., NIGHT, 1.),
            (-3., DAWN, 0.38),
            (12., MORNING, 0.05),
            (38., DAY, 0.),
        ]
    } else {
        [
            (-12., NIGHT, 1.),
            (-5., DUSK, 0.87),
            (2., SUNSET, 0.6),
            (23., DAY, 0.),
        ]
    };
    let idx = ramp.partition_point(|(a, _, _)| *a < alt).clamp(1, 3);
    let (lo, a, stars) = ramp[idx - 1];
    let (hi, b, end) = ramp[idx];
    let f = smooth((alt - lo) / (hi - lo));
    let daylight = smooth((alt - 2.) / 13.);
    let [accent, base, horizon, panel, rim, far, mid, near, disk] =
        std::array::from_fn(|i| mix(rgb(a[i]), rgb(b[i]), f));
    let light = |color: Rgba, target| Hsla::from(mix(color, rgb(target), daylight));
    let title: Hsla = rgb(if daylight > 0.76 {
        0x0c2c42
    } else if daylight > 0.5 {
        0x041726
    } else {
        0xffffff
    })
    .into();
    Palette {
        accent: accent.into(),
        panel: panel.into(),
        base: base.into(),
        rim: rim.into(),
        far: light(far, 0x5a9f93),
        mid: light(mid, 0x2d7668),
        near: light(near, 0x154b49),
        disk: light(disk, 0xffffd9),
        sunlight: light(rgb(0xff9250), 0xffbd36),
        top: light(base, 0x65bdf2),
        bottom: light(mix(base, horizon, 0.62), 0xffefcb),
        title,
        emphasis: if (0.34..=0.76).contains(&daylight) {
            title
        } else if daylight > 0.5 {
            rgb(0x16506b).into()
        } else {
            accent.into()
        },
        daylight,
        stars: stars + (end - stars) * f,
    }
}
