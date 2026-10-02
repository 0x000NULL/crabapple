//! The Crabapple mark, name and icons (`docs/branding/`), and the NES-shaped line drawings
//! (`docs/gui/drawings/`: the television of the Library, the controller of Settings › Controls,
//! the grease-pencil ring sized for a 256x240 frame). The mark is a `ui::mark` sprite; the icons
//! are embedded for the window (`icon::install`) and the exe (`build.rs`).

#![allow(dead_code)]

pub use crate::ui::mark::{parse_mark, Sprite, SPRITE};
use std::sync::OnceLock;

pub const NAME: &str = "Crabapple";
pub const WORDMARK: &str = "CRABAPPLE";
pub const SERIES: &str = "Fruit Basket · No. 7";

pub const MARK_SVG: &str = include_str!("../../docs/branding/logo/crabapple-mark.svg");
pub const MARK_NIGHT_SVG: &str = include_str!("../../docs/branding/logo/crabapple-mark-night.svg");
/// `crabapple.ico`: 16 to 256 px entries.
pub const ICO: &[u8] = include_bytes!("../../docs/branding/icons/crabapple.ico");
pub const ICON_48_PNG: &[u8] = include_bytes!("../../docs/branding/icons/png/crabapple-icon-48.png");
pub const ICON_128_PNG: &[u8] = include_bytes!("../../docs/branding/icons/png/crabapple-icon-128.png");

/// The window icon (`icon::install`).
pub const ICON: crate::icon::Icon = crate::icon::Icon { ico: ICO, ico_name: "crabapple.ico", pngs: &[ICON_48_PNG, ICON_128_PNG], sprite: mark };

/// The controller of the Settings Controls page and the Library's television.
pub const CONTROLLER_CONTROLS: &str = include_str!("../../docs/gui/drawings/controller-controls.svg");
pub const TV_LIBRARY: &str = include_str!("../../docs/gui/drawings/tv-library.svg");
/// The Save states selection ring for a 256x240 frame, and its centre.
pub const PENCIL_RING: &str = include_str!("../../docs/gui/drawings/pencil-ring-nes.svg");
pub const PENCIL_RING_CENTRE: (f32, f32) = (160.0, 177.0);

/// Where the Library's television shows the picture and takes the cartridge.
pub const TV_PICTURE: (f32, f32) = (24.0, 72.0);
pub const TV_CART: (f32, f32) = (77.0, 0.0);

/// The paper mark, parsed once.
pub fn mark() -> &'static Sprite {
    static MARK: OnceLock<Sprite> = OnceLock::new();
    MARK.get_or_init(|| parse_mark(MARK_SVG))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::drawings::{self, Geometry};
    use crate::ui::mark::Px;
    use crate::ui::tokens::{hex, PAPER};

    #[test]
    fn mark_parses_to_the_documented_cells() {
        let s = mark();
        assert_eq!(s.count(Px::Red), 5, "five seeds in a star");
        assert_eq!(s.count(Px::Ink), 54);
        assert_eq!(s.count(Px::Cream), 96);
        assert_eq!(s.count(Px::Shade), 12);
        assert_eq!(s.count(Px::None), 256 - 54 - 96 - 12 - 5);
        assert_eq!(s.at(9, 0), Px::Ink, "stem");
        assert_eq!(s.at(7, 6), Px::Red, "top seed");
        assert_eq!(s.at(0, 0), Px::None);
    }

    #[test]
    fn night_mark_is_the_paper_outline_and_seeds() {
        let day = mark();
        let night = parse_mark(MARK_NIGHT_SVG);
        for i in 0..SPRITE * SPRITE {
            let want = match day.px[i] {
                Px::Ink => Px::Ink,
                Px::Red => Px::Red,
                _ => Px::None,
            };
            assert_eq!(night.px[i], want, "cell {i}");
        }
        let tex = crate::pixels::mark_night(day);
        assert_eq!(tex.iter().filter(|t| **t == crate::pixels::CREAM).count(), 54);
        assert_eq!(tex.iter().filter(|t| **t == crate::pixels::RED).count(), 5);
    }

    #[test]
    fn the_sprite_png_is_the_parsed_mark() {
        let png = include_bytes!("../../docs/branding/logo/png/crabapple-sprite-16.png");
        let (w, h, argb) = crate::icon::decode_argb(png).expect("16 px sprite");
        assert_eq!((w, h), (16, 16));
        let want = mark().argb_paper();
        for i in 0..256 {
            if want[i] >> 24 == 0 {
                assert_eq!(argb[i] >> 24, 0, "cell {i} clear");
            } else {
                assert_eq!(argb[i], want[i], "cell {i}");
            }
        }
    }

    #[test]
    fn icon_bytes_are_an_ico_of_pngs() {
        assert_eq!(&ICO[0..4], &[0, 0, 1, 0]);
        let n = u16::from_le_bytes([ICO[4], ICO[5]]) as usize;
        assert!(n >= 4, "{n} entries");
        assert_eq!(&ICON_48_PNG[..4], b"\x89PNG");
        assert_eq!(&ICON_128_PNG[..4], b"\x89PNG");
        let buf = crate::icon::net_wm_icon(&ICON);
        assert_eq!((buf[0], buf[1]), (48, 48));
        let next = 2 + 48 * 48;
        assert_eq!((buf[next], buf[next + 1]), (128, 128));
    }

    #[test]
    fn controller_drawing_parses() {
        let d = drawings::parse(CONTROLLER_CONTROLS);
        assert_eq!((d.width, d.height), (504.0, 280.0));
        assert_eq!(d.shapes.len(), 17);
        let dots: Vec<_> = d.shapes.iter().filter(|s| s.fill == Some(hex(0xC8322A))).collect();
        assert_eq!(dots.len(), 5, "one callout per button group");
        assert!(dots.iter().all(|s| s.stroke.is_none()));
        assert_eq!(d.shapes.iter().filter(|s| s.stroke_width == 1.0).count(), 5, "five leaders");
        assert_eq!(d.shapes[0].fill, Some(PAPER.bg), "the body is paper");
    }

    #[test]
    fn tv_drawing_parses_and_holds_the_picture() {
        let d = drawings::parse(TV_LIBRARY);
        assert_eq!((d.width, d.height), (436.0, 336.0));
        let ring = d.shapes.iter().find(|s| s.stroke == Some(hex(0xC8322A))).expect("the selection ring");
        assert_eq!(ring.stroke_width, 3.0);
        // the bezel surrounds the 256x240 picture
        let Geometry::Rect { x, y, w, h, .. } = d.shapes[1].geom else { panic!("bezel") };
        let (px, py) = TV_PICTURE;
        assert!(x < px && y < py && x + w > px + 256.0 && y + h > py + 240.0);
        let r = drawings::parse(PENCIL_RING);
        assert_eq!(r.shapes.len(), 1);
        assert_eq!(r.shapes[0].stroke_width, 3.5);
    }

    #[test]
    fn drawings_render() {
        use crate::ui::{Canvas, Fonts};
        let mut c = Canvas::new(520, 360, Fonts::new());
        c.clear(PAPER.bg);
        for svg in [CONTROLLER_CONTROLS, TV_LIBRARY, PENCIL_RING] {
            c.drawing(&drawings::parse(svg), 0.0, 0.0);
        }
        let ink = (0..520).flat_map(|x| (0..360).map(move |y| (x, y))).filter(|&(x, y)| c.pixel(x, y) != PAPER.bg).count();
        assert!(ink > 1000);
    }
}
