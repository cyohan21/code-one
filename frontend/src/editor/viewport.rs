//! Bound syntax work to the visible portion of large files. The Rune field owns the whole text.
use rune::{Span, Waker};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
const LARGE: usize = 96 * 1024;
const BAND: usize = 24;
pub(super) const LINE_HEIGHT: f32 = 19.;
#[derive(Default)]
pub(super) struct Viewport {
    starts: Vec<usize>,
    lines: usize,
    longest: usize,
    band: Rc<Cell<usize>>,
    cache: RefCell<Option<(usize, Vec<Span>)>>,
    pub scroll: Rc<Cell<[f32; 2]>>,
    pub restore: Cell<bool>,
}
impl Viewport {
    pub fn index(&mut self, source: &str) {
        self.cache.get_mut().take();
        self.starts.clear();
        self.longest = 0;
        if source.len() <= LARGE {
            self.lines = source.as_bytes().iter().filter(|&&b| b == b'\n').count() + 1;
            return;
        }
        self.starts.push(0);
        for (i, _) in source.match_indices('\n') {
            self.longest = self
                .longest
                .max(i - self.starts.last().copied().unwrap_or(0));
            self.starts.push(i + 1);
        }
        self.longest = self
            .longest
            .max(source.len() - self.starts.last().copied().unwrap_or(0));
        self.lines = self.starts.len();
    }
    pub fn height(&self) -> f32 {
        // Include the final empty line (if present) and vertical padding.
        (self.lines as f32 * LINE_HEIGHT + 20.).max(140.)
    }
    pub fn large(&self) -> bool {
        !self.starts.is_empty()
    }
    pub fn width(&self, style: rune::TextStyle) -> f32 {
        (self.longest.min(120_000) as f32 * rune::text::advance("M", style) + 20.).max(1.)
    }
    pub fn watch(&self, wake: Option<Waker>) -> impl Fn(rune::ScrollPos) + 'static {
        let band = self.band.clone();
        let scroll = self.scroll.clone();
        let large = self.large();
        move |pos| {
            scroll.set(pos.offset);
            let visible = (pos.offset[1].max(0.) / LINE_HEIGHT) as usize / BAND;
            if band.replace(visible) != visible
                && large
                && let Some(wake) = &wake
            {
                wake();
            }
        }
    }
    pub fn paint(&self, path: &str, text: &str) -> Vec<Span> {
        let Some(lang) = rune_kit::syntax::lang_for_path(path) else {
            return vec![];
        };
        let band = self.band.get();
        if let Some((key, spans)) = &*self.cache.borrow()
            && *key == band
        {
            return spans.clone();
        }
        let line = band.saturating_mul(BAND);
        let begin = *self.starts.get(line.saturating_sub(BAND)).unwrap_or(&0);
        let end = self
            .starts
            .get(line.saturating_add(2 * BAND + 128))
            .copied()
            .unwrap_or(text.len())
            .min(text.floor_char_boundary(begin.saturating_add(LARGE).min(text.len())));
        let spans = rune_kit::syntax::SyntaxTheme::neutral(true).spans(
            &rune_kit::syntax::highlight(Some(lang), &text[begin..end]),
            begin,
        );
        *self.cache.borrow_mut() = Some((band, spans.clone()));
        spans
    }
}
