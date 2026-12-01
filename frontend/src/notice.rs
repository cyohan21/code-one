use rune::{Tx, time::Instant};
use std::{ops::Deref, time::Duration};

const HOLD: Duration = Duration::from_secs(10);
const FADE: Duration = Duration::from_millis(300);

#[derive(Default)]
pub(crate) struct Notice {
    text: String,
    started: Option<Instant>,
}

impl From<String> for Notice {
    fn from(text: String) -> Self {
        Self {
            started: (!text.is_empty()).then(Instant::now),
            text,
        }
    }
}

impl From<&str> for Notice {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

impl Deref for Notice {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl Notice {
    pub(crate) fn clear(&mut self) {
        *self = Self::default();
    }

    pub(crate) fn opacity(&self) -> f32 {
        let Some(start) = self.started else { return 0. };
        1. - (start.elapsed().saturating_sub(HOLD).as_secs_f32() / FADE.as_secs_f32()).min(1.)
    }

    pub(crate) fn tick(&mut self, tx: &mut Tx) -> bool {
        let Some(start) = self.started else {
            return false;
        };
        let elapsed = start.elapsed();
        if elapsed < HOLD {
            tx.wake_after(HOLD - elapsed);
            return false;
        }
        if elapsed < HOLD + FADE {
            tx.wake_after(Duration::from_millis(16));
        } else {
            self.clear();
        }
        true
    }
}
