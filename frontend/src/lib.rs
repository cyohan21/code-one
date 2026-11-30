use rune::{AppSpec, Cx, El, col, text, tok};

#[derive(Default)]
pub struct Workspace;

fn view(_: &Workspace, _: &mut Cx<Workspace>) -> El {
    let palette = tok::theme(true);
    col().w_full().h_full().center().fill(palette.bg).child(
        text("Code: One")
            .font(tok::type_::TITLE)
            .color(palette.text),
    )
}

pub fn app() -> AppSpec<Workspace> {
    AppSpec::new("Code: One", (1120., 760.), Workspace::default, view)
}
