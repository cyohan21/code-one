use super::{btn, send};
use crate::{Workspace, appearance::kit};
use rune::{El, ScrollSpec, SurfaceFit, col, el, row, text};
use rune_kit::{ScrollBar, ScrollBarStyle};
use serde_json::{Value, json};

#[derive(Default)]
pub(super) struct Files {
    pub files: Vec<Value>,
    pub document: Option<Value>,
    pub source: bool,
    expanded: bool,
    pub images: Option<rune::ImageCache>,
}
impl Files {
    pub fn clear(&mut self) {
        self.files.clear();
        self.document = None;
        self.expanded = false;
    }
    pub fn view(&self, task: Option<&str>, busy: bool) -> El {
        let mut view = col().w_full().gap(4.);
        if self.files.is_empty() {
            return view;
        }
        view = view.child(
            btn(&format!("Plan files · {}", self.files.len()), "plan-files")
                .self_start()
                .on_press(|s: &mut Workspace| {
                    s.permissions.plans.expanded = !s.permissions.plans.expanded
                }),
        );
        if self.expanded {
            for file in &self.files {
                let name = file["name"].as_str().unwrap_or_default();
                let provider = file["provider"].as_str().unwrap_or_default();
                let request =
                    json!({"action":"tools.plan_read","task":task,"path":name,"provider":provider});
                view = view.child(
                    btn(
                        &format!("{name} · {provider}"),
                        &format!("plan-file/{provider}/{name}"),
                    )
                    .self_start()
                    .disabled(busy)
                    .on_press(move |s: &mut Workspace| send(s, request.clone())),
                );
            }
        }
        view
    }
}
pub(crate) fn dialog(s: &Workspace, root: El) -> El {
    let plans = &s.permissions.plans;
    let Some(document) = &plans.document else {
        return root;
    };
    let name = document["name"].as_str().unwrap_or("Plan document");
    let body = document["document"]["text"].as_str().unwrap_or_default();
    let source = plans.source || name.ends_with(".txt");
    let mut content = col()
        .key("plan-document-scroll")
        .w_full()
        .shrink()
        .min_h(0.)
        .h(420.)
        .max_h(550.)
        .padding(16.)
        .scroll(ScrollSpec::default());
    content = if source {
        content.child(
            text(body)
                .w_full()
                .wrap_anywhere()
                .selectable(true)
                .font(rune::tok::type_::MONO_CAPTION)
                .color(kit().c.text_base),
        )
    } else if name.ends_with(".svg") {
        let image = plans
            .images
            .as_ref()
            .map(|cache| cache.svg(body.as_bytes().to_vec(), 1024., 1.));
        if let Some(image) = image {
            content.child(
                el().role("image")
                    .label(format!("Mockup: {name}"))
                    .w_full()
                    .h(340.)
                    .pixels_fit(image.pixels(), SurfaceFit::Fit),
            )
        } else {
            content.child(text("Preview unavailable"))
        }
    } else {
        content.child(crate::shell::reply_markdown(body, false, None))
    };
    let mut layers = vec![];
    rune_kit::Dialog::new("plan-document-preview", name)
        .open(true)
        .fit()
        .width((s.window_width - 32.).clamp(240., 820.))
        .on_close(|s: &mut Workspace| s.permissions.plans.document = None)
        .child(
            row().w_full().gap(8.).px(16.).child(
                btn(
                    if source { "Preview" } else { "Source" },
                    "plan-document-source",
                )
                .on_press(|s: &mut Workspace| {
                    s.permissions.plans.source = !s.permissions.plans.source
                }),
            ),
        )
        .child(
            text(document["directory"].as_str().unwrap_or_default())
                .px(16.)
                .w_full()
                .wrap_anywhere()
                .selectable(true)
                .font(rune::tok::type_::LABEL)
                .color(kit().c.text_muted),
        )
        .child(content.scroll_bar_styled(ScrollBarStyle::from_kit(kit()).inside().always_visible()))
        .build(kit(), &mut layers);
    root.children(layers)
}
