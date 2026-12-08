//! Window regions in physical pixels. Odd dimensions leave the extra pixel in the second panel.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum ScreenLayout {
    #[default]
    Single,
    Automatic,
    Columns,
    Rows,
}

impl ScreenLayout {
    pub(crate) const ALL: [Self; 4] = [Self::Single, Self::Automatic, Self::Columns, Self::Rows];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Single => "Una vista",
            Self::Automatic => "Dos vistas · automático",
            Self::Columns => "Dos vistas · columnas",
            Self::Rows => "Dos vistas · filas",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Panel {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Panel {
    fn fitted_area_score(self) -> u128 {
        // A fitted 4:3 picture has width min(3w, 4h) / 3 and height min(3w, 4h) / 4.
        // Twelve times its area compares the layouts exactly, even for odd-sized panels.
        let size = (3 * u128::from(self.width)).min(4 * u128::from(self.height));
        size * size
    }
}

pub(crate) fn panels(width: u32, height: u32, layout: ScreenLayout) -> [Option<Panel>; 2] {
    if width == 0 || height == 0 {
        return [None, None];
    }
    let full = Panel {
        x: 0,
        y: 0,
        width,
        height,
    };
    if layout == ScreenLayout::Single || (width == 1 && height == 1) {
        return [Some(full), None];
    }

    let half_w = width / 2;
    let columns = [
        Panel {
            width: half_w,
            ..full
        },
        Panel {
            x: half_w,
            width: width - half_w,
            ..full
        },
    ];
    let half_h = height / 2;
    let rows = [
        Panel {
            height: half_h,
            ..full
        },
        Panel {
            y: half_h,
            height: height - half_h,
            ..full
        },
    ];
    let score = |pair: [Panel; 2]| pair[0].fitted_area_score() + pair[1].fitted_area_score();
    let use_columns = width >= 2
        && (height == 1
            || match layout {
                ScreenLayout::Columns => true,
                ScreenLayout::Rows => false,
                _ => score(columns) >= score(rows),
            });
    if use_columns { columns } else { rows }.map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forced_layouts_preserve_all_pixels_and_fallback_on_thin_surfaces() {
        assert_eq!(panels(1001, 1001, ScreenLayout::Columns)[1].unwrap().x, 500);
        assert_eq!(panels(1001, 1001, ScreenLayout::Rows)[1].unwrap().y, 500);
        assert_eq!(panels(1, 1001, ScreenLayout::Columns)[1].unwrap().y, 500);
        assert_eq!(panels(1001, 1, ScreenLayout::Rows)[1].unwrap().x, 500);
    }

    #[test]
    fn empty_and_single_pixel_surfaces_never_get_empty_views() {
        for (w, h) in [(0, 0), (0, 99), (99, 0)] {
            assert_eq!(panels(w, h, ScreenLayout::Automatic), [None, None]);
        }
        assert_eq!(
            panels(1, 1, ScreenLayout::Automatic),
            panels(1, 1, ScreenLayout::Single)
        );
        assert_eq!(panels(1, 1, ScreenLayout::Automatic)[0].unwrap().width, 1);
        assert_eq!(panels(1, 5, ScreenLayout::Automatic)[1].unwrap().y, 2);
        assert_eq!(panels(5, 1, ScreenLayout::Automatic)[1].unwrap().x, 2);
    }

    #[test]
    fn chooses_the_layout_with_more_visible_four_by_three_content() {
        for (width, height, x, y) in [
            (1920, 1080, 960, 0),
            (3441, 1440, 1720, 0),
            (1080, 1081, 0, 540),
            (900, 1600, 0, 800),
            (800, 600, 400, 0), // equal scores prefer side by side
        ] {
            let second = panels(width, height, ScreenLayout::Automatic)[1].unwrap();
            assert_eq!((second.x, second.y), (x, y));
        }
    }

    #[test]
    fn panels_cover_each_pixel_once() {
        for width in 1..=25 {
            for height in 1..=25 {
                let [first, second] = panels(width, height, ScreenLayout::Automatic);
                let first = first.unwrap();
                assert_eq!((first.x, first.y), (0, 0));
                if let Some(second) = second {
                    assert!(first.width > 0 && second.width > 0);
                    assert!(first.height > 0 && second.height > 0);
                    assert_eq!(
                        (second.x + second.width, second.y + second.height),
                        (width, height)
                    );
                    if second.x > 0 {
                        assert_eq!((first.width, first.height, second.y), (second.x, height, 0));
                    } else {
                        assert_eq!(
                            (first.width, first.height, second.width),
                            (width, second.y, width)
                        );
                    }
                } else {
                    assert_eq!((width, height), (1, 1));
                }
            }
        }
    }

    #[test]
    fn single_view_keeps_full_dimensions_and_large_sizes_fit() {
        let full = Panel {
            x: 0,
            y: 0,
            width: u32::MAX,
            height: u32::MAX,
        };
        assert_eq!(
            panels(full.width, full.height, ScreenLayout::Single),
            [Some(full), None]
        );
        let second = panels(full.width, full.height, ScreenLayout::Automatic)[1].unwrap();
        assert_eq!(second.y + second.height, u32::MAX);
    }
}
