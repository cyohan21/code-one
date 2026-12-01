//! Appearance follows the platform until this installation selects an override.
use crate::{Workspace, appearance::kit};
use rune::{El, TextStyle, col, el, row, text};
use rune_kit::Select;

#[derive(Clone, Copy, PartialEq)]
enum OptionKind {
    Scheme,
    Motion,
}
impl OptionKind {
    fn key(self) -> &'static str {
        match self {
            Self::Scheme => "color-scheme",
            Self::Motion => "reduce-motion",
        }
    }
    fn options(self) -> [&'static str; 3] {
        match self {
            Self::Scheme => ["System", "Light", "Dark"],
            Self::Motion => ["System", "Off", "On"],
        }
    }
    fn read(self) -> Option<bool> {
        let choice = read_preference(self.key())?;
        self.parse(&choice)
    }
    fn parse(self, choice: &str) -> Option<bool> {
        let options = self.options();
        if choice == options[1] {
            Some(false)
        } else if choice == options[2] {
            Some(true)
        } else {
            None
        }
    }
    fn save(self, choice: &str) -> Result<(), String> {
        save_preference(self.key(), choice)
    }
}
pub(super) fn read_preference(key: &str) -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()?
            .local_storage()
            .ok()??
            .get_item(key)
            .ok()
            .flatten()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::fs::read_to_string(code_one_protocol::profile().ok()?.join(key)).ok()
    }
}

pub(super) fn save_preference(key: &str, choice: &str) -> Result<(), String> {
    #[cfg(target_arch = "wasm32")]
    {
        let storage = web_sys::window()
            .and_then(|w| w.local_storage().ok().flatten())
            .ok_or("Browser preference storage is unavailable.")?;
        storage
            .set_item(key, choice)
            .map_err(|_| "Could not save this preference.".into())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::io::Write;
        let write = || -> std::io::Result<()> {
            let root = code_one_protocol::profile()?;
            std::fs::create_dir_all(&root)?;
            let mut file = tempfile::NamedTempFile::new_in(&root)?;
            file.write_all(choice.as_bytes())?;
            file.persist(root.join(key))?;
            Ok(())
        };
        write().map_err(|e| e.to_string())
    }
}

#[derive(Default)]
pub(super) struct Preferences {
    pub dark: Option<bool>,
    pub reduced_motion: Option<bool>,
    menu: Option<OptionKind>,
    error: Option<String>,
}
impl Preferences {
    pub fn load() -> Self {
        Self {
            dark: OptionKind::Scheme.read(),
            reduced_motion: OptionKind::Motion.read(),
            ..Self::default()
        }
    }
    pub fn dismiss(&mut self) {
        self.menu = None;
    }
    fn row(
        &self,
        kind: OptionKind,
        label: &'static str,
        description: &'static str,
        overlays: &mut Vec<El>,
    ) -> El {
        let chosen = match kind {
            OptionKind::Scheme => self.dark,
            OptionKind::Motion => self.reduced_motion,
        };
        let options = kind.options();
        let select = Select::new(kind.key(), &options)
            .label(label)
            .current(Some(options[chosen.map_or(0, |b| 1 + b as usize)]))
            .open(self.menu == Some(kind))
            .step_closed(true)
            .on_toggle(move |s: &mut Workspace| {
                s.appearance.menu = (s.appearance.menu != Some(kind)).then_some(kind)
            })
            .on_close(|s: &mut Workspace| s.appearance.dismiss())
            .on_choose(move |s: &mut Workspace, choice, _| {
                s.appearance.dismiss();
                s.appearance.error = kind.save(choice).err();
                if s.appearance.error.is_none() {
                    let value = kind.parse(choice);
                    match kind {
                        OptionKind::Scheme => s.appearance.dark = value,
                        OptionKind::Motion => s.appearance.reduced_motion = value,
                    }
                }
            })
            .build(kit(), overlays);
        let c = &kit().c;
        row()
            .min_h(76.)
            .w_full()
            .center_y()
            .gap(10.)
            .child(
                col()
                    .grow(1.)
                    .shrink()
                    .min_w(0.)
                    .gap(4.)
                    .child(
                        text(label)
                            .font(TextStyle::new(13., 530.))
                            .color(c.text_base),
                    )
                    .child(
                        text(description)
                            .font(TextStyle::new(13., 440.))
                            .color(c.text_muted)
                            .wrap(),
                    ),
            )
            .child(select)
    }
    pub fn view(&self, overlays: &mut Vec<El>) -> El {
        let c = &kit().c;
        let group = col()
            .w_full()
            .px(20.)
            .fill(c.layer_01)
            .radius(8.)
            .border(1., c.border_muted)
            .child(self.row(
                OptionKind::Scheme,
                "Color scheme",
                "Follow the system or choose a light or dark appearance.",
                overlays,
            ))
            .child(el().w_full().h(1.).fill(c.border_muted))
            .child(self.row(
                OptionKind::Motion,
                "Reduce motion",
                "Limit interface animation and transitions.",
                overlays,
            ));
        let mut page = col()
            .w_full()
            .gap(12.)
            .child(crate::settings::page_title("Appearance"))
            .child(group);
        if let Some(error) = &self.error {
            page = page.child(text(error).role("alert").color(c.text_base));
        }
        page
    }
}
