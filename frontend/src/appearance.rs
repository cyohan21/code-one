//! Use the reference app’s Rune tokens and fonts in every workspace layout.
use rune::Theme;
use std::{cell::Cell, sync::OnceLock};

thread_local! { static DARK: Cell<bool> = const { Cell::new(true) }; }

pub fn set_dark(dark: bool) {
    DARK.set(dark);
}

fn theme(dark: bool) -> &'static Theme {
    static THEMES: [OnceLock<Theme>; 2] = [const { OnceLock::new() }; 2];
    THEMES[dark as usize].get_or_init(|| {
        Theme::from_json(include_str!("../assets/theme.json"), dark).expect("bundled theme")
    })
}

pub fn color(name: &str) -> rune::Color {
    theme(DARK.get())
        .try_color(name)
        .unwrap_or_else(|| rune_theme_opencode::theme(DARK.get()).color(&format!("v2-{name}")))
}

pub fn kit() -> &'static rune_kit::Kit {
    static KITS: [OnceLock<rune_kit::Kit>; 4] = [const { OnceLock::new() }; 4];
    let dark = DARK.get();
    KITS[(dark as usize) * 2 + rune::theme::blends_srgb() as usize].get_or_init(|| {
        let mut k = rune_theme_opencode::kit(dark).clone();
        let c = &mut k.c;
        c.bg_base = color("background-bg-base");
        c.bg_deep = color("background-bg-deep");
        c.layer_01 = color("background-bg-layer-01");
        c.layer_02 = color("background-bg-layer-02");
        c.layer_03 = color("background-bg-layer-03");
        c.layer_04 = color("background-bg-layer-04");
        c.bg_accent = color("background-bg-accent");
        c.bg_button_neutral = color("background-bg-button-neutral");
        c.bg_icon_button_contrast = color("background-bg-icon-button-contrast");
        c.text_base = color("text-text-base");
        c.text_muted = color("text-text-muted");
        c.text_faint = color("text-text-faint");
        c.text_accent = color("text-text-accent");
        c.text_contrast = color("text-text-contrast");
        c.icon_base = color("icon-icon-base");
        c.icon_muted = color("icon-icon-muted");
        c.icon_faint = color("icon-icon-faint");
        c.icon_accent = color("icon-icon-accent");
        c.border_base = color("border-border-base");
        c.border_muted = color("border-border-muted");
        c.border_strong = color("border-border-strong");
        c.border_focus = color("border-border-focus");
        c.hover = color("overlay-simple-overlay-hover");
        c.pressed = color("overlay-simple-overlay-pressed");
        c.scrim = color("overlay-simple-overlay-scrim");
        k
    })
}

pub const FONTS: &[&[u8]] = &[
    include_bytes!("../assets/fonts/Manrope.ttf"),
    include_bytes!("../assets/fonts/OpenMono-Regular.ttf"),
    include_bytes!("../assets/fonts/OpenMono-Bold.ttf"),
    include_bytes!("../assets/fonts/OpenMono-Italic.ttf"),
];

pub fn palette() -> rune::tok::Theme {
    let c = &kit().c;
    rune::tok::Theme {
        bg: c.bg_base,
        card: c.bg_deep,
        card_border: c.border_muted,
        text: c.text_base,
        text_secondary: c.text_muted,
        separator: c.border_muted,
        control_track: c.layer_02,
        control_off: c.bg_button_neutral,
        indicator: c.text_accent,
        knob: c.knob,
        hover: c.hover,
        press: c.pressed,
        ..rune::tok::theme(DARK.get())
    }
}
