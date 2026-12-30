//! Home scenery is independent of provider/session chrome. Match the browser's sRGB ramp.
use super::mix;
use gpui::{rgb, Hsla};

#[derive(Clone, Copy)]
pub(crate) struct Palette {
    pub accent: Hsla,
    pub panel: Hsla,
    pub base: Hsla,
    pub tray: Hsla,
    pub rim: Hsla,
    pub forest: [Hsla; 3],
    pub glow: [Hsla; 6],
    pub disk: Hsla,
    pub sunlight: Hsla,
    pub title: Hsla,
    pub stars: f32,
    pub daylight: f32,
}

// Six overlapping pools of light, distant to near forest, accent, panel, rim, disk.
const NIGHT: [u32; 13] = [
    0x24234b, 0x283568, 0x253664, 0x253664, 0x5867a4, 0x7686cc, 0x323f65, 0x202a4d, 0x11162c,
    0xbbc9ff, 0x1b2136, 0x485988, 0xfffeea,
];
const DAWN: [u32; 13] = [
    0x684d98, 0x995e87, 0x565393, 0xf98572, 0xffd49e, 0xff9486, 0x865471, 0x533b5e, 0x2a223d,
    0xffc8b3, 0x30232f, 0xc27879, 0xffe6bc,
];
const MORNING: [u32; 13] = [
    0x57a3bd, 0x8bd6cc, 0x7abaec, 0xffaa70, 0xffedb4, 0xffca72, 0x54878a, 0x31535d, 0x122934,
    0xa7eadf, 0x1b3433, 0x69b7ac, 0xfff3ad,
];
const DAY: [u32; 13] = [
    0x468de3, 0x80d5ef, 0x78c3f7, 0xffb071, 0xffedb3, 0xffc381, 0x437984, 0x1d4753, 0x0c242e,
    0xa0dbff, 0x1b2e3b, 0x5094bc, 0xfffde4,
];
const SUNSET: [u32; 13] = [
    0x5b448e, 0x965477, 0x914e67, 0xff5728, 0xffc674, 0xff864a, 0x994f49, 0x612f41, 0x301929,
    0xffb47f, 0x28201c, 0xd17a4a, 0xffde87,
];
const DUSK: [u32; 13] = [
    0x4e3381, 0x624491, 0x563884, 0x934869, 0xd97787, 0x8253bb, 0x604672, 0x382c55, 0x1b1734,
    0xdcb7ff, 0x292337, 0x8559a0, 0xffd6a4,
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
    let color = |i: usize| Hsla::from(mix(rgb(a[i]), rgb(b[i]), f));
    Palette {
        glow: std::array::from_fn(color),
        forest: std::array::from_fn(|i| color(6 + i)),
        accent: color(9),
        panel: color(10),
        rim: color(11),
        base: rgb(0).into(),
        tray: rgb(0x0b0b0c).into(),
        title: rgb(0xf6f6f7).into(),
        disk: mix(color(12).to_rgb(), rgb(0xffffd9), daylight).into(),
        sunlight: mix(rgb(0xff9250), rgb(0xffbd36), daylight).into(),
        daylight,
        stars: stars + (end - stars) * f,
    }
}
