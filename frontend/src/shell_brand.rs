//! The product wordmark is drawn on a seven-row grid. Each letter's interlaced
//! rows register from opposite sides, then hold their final pose on Rune's clock.
use rune::{Beat, Color, Easing, El, Sequence, Shape, canvas, el, memo, oklch};

#[derive(Clone, Copy, Hash)]
pub(crate) enum Size {
    Compact,
    Display,
}

// Rows are written in reading order so the artwork is editable at its native resolution.
type Glyph = [&'static str; 7];
const C: Glyph = [
    ".###.", "#...#", "#....", "#....", "#....", "#...#", ".###.",
];
const LOWER_O: Glyph = [
    ".....", ".....", ".###.", "#...#", "#...#", "#...#", ".###.",
];
const D: Glyph = [
    "....#", "....#", ".##.#", "#..##", "#...#", "#...#", ".####",
];
const E: Glyph = [
    ".....", ".....", ".###.", "#...#", "#####", "#....", ".###.",
];
const COLON: Glyph = ["..", "..", "##", "##", "..", "##", "##"];
const O: Glyph = [
    ".###.", "#...#", "#...#", "#...#", "#...#", "#...#", ".###.",
];
const N: Glyph = [
    ".....", ".....", "#.##.", "##..#", "#...#", "#...#", "#...#",
];
const LETTERING: [Glyph; 8] = [C, LOWER_O, D, E, COLON, O, N, E];

const EVEN_ROWS: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(-6.0, 0.0),
    Beat::new(0.10).opacity(0.78).translate(-3.0, 0.0),
    Beat::new(0.30).easing(Easing::EASE_OUT),
];
const ODD_ROWS: &[Beat] = &[
    Beat::new(0.0).opacity(0.0).translate(6.0, 0.0),
    Beat::new(0.10).opacity(0.78).translate(3.0, 0.0),
    Beat::new(0.30).easing(Easing::EASE_OUT),
];

pub(super) fn wordmark(size: Size) -> El {
    let kit = crate::appearance::kit();
    let ink = kit.c.text_base;
    let (cell, gap) = match size {
        Size::Compact => (2.3, 0.0),
        Size::Display => (5.0, 0.6),
    };
    let accent = if kit.dark {
        oklch(0.86, 0.14, 160.0)
    } else {
        oklch(0.47, 0.11, 160.0)
    };
    let cache = match size {
        Size::Compact => "code-one-titlebar-wordmark",
        Size::Display => "code-one-wordmark",
    };
    memo(cache, (ink, accent), || {
        let mut mark = el().role("img").label_static("Code: One");
        if matches!(size, Size::Compact) {
            // A cached nearest-neighbour texture keeps the persistent titlebar to one quad.
            let width = LETTERING.iter().map(|g| g[0].len()).sum::<usize>() + LETTERING.len() + 1;
            let texture = compact_texture(width, ink, accent);
            return mark
                .size(width as f32 * cell, 7.0 * cell)
                .pixels(&texture)
                .image_filter(rune::ImageFilter::Nearest)
                .sequence(Sequence::new(EVEN_ROWS));
        }
        let mut x = 0.0;
        for (index, glyph) in LETTERING.iter().enumerate() {
            let color = if index == 4 { accent } else { ink };
            let width = glyph[0].len() as f32 * cell;
            for (parity, beats) in [EVEN_ROWS, ODD_ROWS].into_iter().enumerate() {
                let pixels = raster_rows(glyph, parity, cell, gap, color);
                let delay = index as f64 * 0.065 + parity as f64 * 0.055;
                mark = mark.child(
                    canvas(pixels)
                        .key(format!("glyph-{index}-{parity}"))
                        .absolute(x, 0.0)
                        .size(width, 7.0 * cell)
                        .a11y_hidden()
                        .sequence(Sequence::new(beats).delay(delay)),
                );
            }
            x += width + if index == 4 { 3.0 * cell } else { cell };
        }
        mark.size(x - cell, 7.0 * cell)
    })
}

// Rune compares image handles when it verifies a reused region. Keep a stable handle
// for the current palette even if the titlebar subtree is independently rebuilt.
fn compact_texture(width: usize, ink_color: Color, accent: Color) -> rune::Pixels {
    type Tile = (Color, Color, rune::Pixels);
    thread_local! { static TILE: std::cell::RefCell<Option<Tile>> = const { std::cell::RefCell::new(None) }; }
    TILE.with_borrow_mut(|tile| {
        if let Some((ink, colon, texture)) = tile
            && *ink == ink_color
            && *colon == accent
        {
            return texture.clone();
        }
        let mut rgba = vec![0; width * 7 * 4];
        let mut left = 0;
        for (index, glyph) in LETTERING.iter().enumerate() {
            let color = if index == 4 { accent } else { ink_color };
            let ink = color
                .premul_srgb(1.0)
                .map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
            for (y, row) in glyph.iter().enumerate() {
                for (x, pixel) in row.bytes().enumerate() {
                    if pixel == b'#' {
                        let start = (y * width + left + x) * 4;
                        rgba[start..start + 4].copy_from_slice(&ink);
                    }
                }
            }
            left += glyph[0].len() + if index == 4 { 3 } else { 1 };
        }
        let texture = rune::Pixels::new();
        texture.set(width as u32, 7, rgba);
        *tile = Some((ink_color, accent, texture.clone()));
        texture
    })
}

fn raster_rows(glyph: &Glyph, parity: usize, cell: f32, gap: f32, color: Color) -> Shape {
    let mut pixels = Shape::new();
    for (y, row) in glyph.iter().enumerate().skip(parity).step_by(2) {
        for (x, pixel) in row.bytes().enumerate() {
            if pixel == b'#' {
                pixels = pixels.rect(
                    [x as f32 * cell, y as f32 * cell, cell - gap, cell - gap],
                    color,
                );
            }
        }
    }
    pixels
}
