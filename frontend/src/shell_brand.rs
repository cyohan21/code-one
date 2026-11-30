use rune::{Beat, El, Sequence, Shape, canvas, memo, tok};

// Each mask is one scanline of a five-pixel-wide letter.
const LETTERS: [[u8; 7]; 8] = [
    [14, 17, 16, 16, 16, 17, 14],
    [0, 0, 14, 17, 17, 17, 14],
    [1, 1, 13, 19, 17, 17, 15],
    [0, 0, 14, 17, 31, 16, 14],
    [0, 0, 3, 3, 0, 3, 3],
    [14, 17, 17, 17, 17, 17, 14],
    [0, 0, 22, 25, 17, 17, 17],
    [0, 0, 14, 17, 31, 16, 14],
];

pub fn wordmark() -> El {
    let ink = tok::theme(true).text;
    memo("home-wordmark", ink, || {
        let mut shape = Shape::new();
        let mut left = 0;
        for (i, glyph) in LETTERS.iter().enumerate() {
            let width = if i == 4 { 2 } else { 5 };
            let color = if i == 4 {
                rune::Color::p3(0.39, 0.90, 0.66)
            } else {
                ink
            };
            for (y, row) in glyph.iter().enumerate() {
                for x in 0..width {
                    if row & (1 << (width - 1 - x)) != 0 {
                        shape =
                            shape.rect([((left + x) * 4) as f32, (y * 4) as f32, 3.6, 3.6], color);
                    }
                }
            }
            left += width + if i == 4 { 3 } else { 1 };
        }
        const REVEAL: &[Beat] = &[Beat::new(0.).opacity(0.).translate(0., 3.), Beat::new(0.24)];
        canvas(shape)
            .role("img")
            .label("Code: One")
            .size(((left - 1) * 4) as f32, 28.)
            .sequence(Sequence::new(REVEAL))
    })
}
