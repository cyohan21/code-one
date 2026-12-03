use super::*;
use rune::Mods;

fn event(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::default(),
    }
}
fn editor(source: &str) -> TextEdit {
    let at = source.find('¦').unwrap();
    let mut edit = TextEdit::new(source.replace('¦', ""));
    edit.set_selection(at, at);
    edit
}
fn press(source: &str, lang: &str, key: Key) -> TextEdit {
    let mut edit = editor(source);
    plan(&edit, Some(lang), &event(key))
        .expect("indent action")
        .apply(&mut edit);
    edit
}

#[test]
fn enter_matrix_covers_every_supported_structural_language() {
    for (lang, header, unit) in [
        ("c", "int main(void)", "    "),
        ("cpp", "class Widget", "    "),
        ("objective-cpp", "void run()", "    "),
        ("rust", "fn main()", "    "),
        ("javascript", "function run()", "  "),
        ("jsx", "function View()", "  "),
        ("typescript", "class Widget", "  "),
        ("tsx", "function View()", "  "),
        ("angular-ts", "class Widget", "  "),
        ("java", "class Widget", "    "),
        ("csharp", "class Widget", "    "),
        ("go", "func main()", "\t"),
        ("swift", "class Widget", "    "),
        ("kotlin", "class Widget", "    "),
        ("kts", "fun run()", "    "),
        ("scala", "class Widget", "    "),
        ("groovy", "class Widget", "    "),
        ("dart", "class Widget", "    "),
        ("php", "function run()", "    "),
        ("css", ".widget", "  "),
        ("scss", ".widget", "  "),
        ("less", ".widget", "  "),
        ("json", "", "  "),
        ("jsonc", "", "  "),
        ("json5", "", "  "),
        ("jsonl", "", "    "),
        ("graphql", "type Widget", "    "),
        ("hcl", "resource widget", "    "),
        ("tf", "resource widget", "    "),
        ("tfvars", "widget =", "    "),
        ("protobuf", "message Widget", "    "),
        ("solidity", "contract Widget", "    "),
        ("glsl", "void main()", "    "),
        ("hlsl", "void main()", "    "),
        ("wgsl", "fn main()", "    "),
        ("zig", "fn main() void", "    "),
        ("powershell", "function Run", "    "),
        ("python", "values =", "    "),
        ("gdscript", "var values =", "    "),
        ("ruby", "values =", "  "),
        ("lua", "values =", "    "),
        ("sh", "run()", "    "),
        ("bash", "run()", "    "),
        ("zsh", "run()", "    "),
    ] {
        let prefix = if header.is_empty() {
            String::new()
        } else {
            format!("{header} ")
        };
        let source = format!("{prefix}{{¦}}");
        let edit = press(&source, lang, Key::Enter);
        assert_eq!(edit.text, format!("{prefix}{{\n{unit}\n}}"), "{lang}");
        assert_eq!(
            &edit.text[..edit.focus],
            format!("{prefix}{{\n{unit}"),
            "caret {lang}"
        );
        let close = press(&format!("{prefix}{{\n{unit}¦"), lang, Key::Text("}".into()));
        assert_eq!(close.text, format!("{prefix}{{\n}}"), "closer {lang}");
    }
}

#[test]
fn file_extensions_resolve_to_language_rules() {
    for (path, language) in [
        ("main.c", "c"),
        ("widget.cpp", "cpp"),
        ("widget.hpp", "cpp"),
        ("main.rs", "rust"),
        ("main.go", "go"),
        ("widget.py", "python"),
        ("view.tsx", "tsx"),
        ("Main.java", "java"),
        ("Widget.cs", "csharp"),
        ("Widget.swift", "swift"),
        ("main.kt", "kotlin"),
        ("main.dart", "dart"),
        ("main.php", "php"),
        ("main.rb", "ruby"),
        ("main.lua", "lua"),
        ("run.sh", "zsh"),
    ] {
        assert_eq!(
            rune_kit::syntax::lang_for_path(path),
            Some(language),
            "{path}"
        );
    }
}

#[test]
fn keyword_blocks_cover_functions_classes_and_control_flow() {
    for (lang, line) in [
        ("python", "def run():"),
        ("python", "class Widget:"),
        ("python", "async def run():"),
        ("python", "if ready:"),
        ("python", "else:"),
        ("python", "try:"),
        ("python", "except ValueError:"),
        ("python", "case 1:"),
        ("gdscript", "func run():"),
        ("ruby", "class Widget"),
        ("ruby", "def run"),
        ("ruby", "items.each do |item|"),
        ("lua", "local function run()"),
        ("lua", "function run()"),
        ("lua", "if ready then"),
        ("lua", "for i=1,3 do"),
        ("sh", "if ready; then"),
        ("bash", "while true; do"),
        ("zsh", "else"),
    ] {
        let unit = if lang == "ruby" { "  " } else { "    " };
        assert_eq!(
            press(&format!("{line}¦"), lang, Key::Enter).text,
            format!("{line}\n{unit}"),
            "{lang}: {line}"
        );
    }
}

#[test]
fn preserves_neighbor_indentation_and_aligns_nested_closers() {
    for (unit, lang) in [
        ("  ", "c"),
        ("    ", "javascript"),
        ("\t", "rust"),
        ("        ", "cpp"),
    ] {
        let source = format!("class Widget {{\n{unit}void run() {{¦}}\n}}");
        let expected = format!("class Widget {{\n{unit}void run() {{\n{unit}{unit}\n{unit}}}\n}}");
        assert_eq!(
            press(&source, lang, Key::Enter).text,
            expected,
            "{lang} {unit:?}"
        );
        let source = format!("class Widget {{\n{unit}void run() {{\n{unit}{unit}¦");
        let expected = format!("class Widget {{\n{unit}void run() {{\n{unit}}}");
        assert_eq!(press(&source, lang, Key::Text("}".into())).text, expected);
    }
}

#[test]
fn comments_and_strings_do_not_open_blocks() {
    for (lang, text) in [
        ("c", "// {"),
        ("cpp", "/* {"),
        ("rust", "let s = \"{\";"),
        ("javascript", "const s = `{"),
        ("python", "# class Widget:"),
        ("python", "s = \"class Widget:\""),
        ("python", "\"\"\"\nclass Widget:"),
        ("ruby", "# def run"),
        ("lua", "-- if ready then"),
        ("sh", "# then"),
        ("csharp", "var s = \"{\";"),
        ("css", "/* rule {"),
        ("c", "printf(\"\\\"{\");"),
    ] {
        assert_eq!(
            press(&format!("{text}¦"), lang, Key::Enter).text,
            format!("{text}\n"),
            "{lang}: {text}"
        );
    }
    for (lang, text) in [
        ("rust", "fn run() { // comment"),
        ("python", "def run(): # comment"),
    ] {
        assert_eq!(
            press(&format!("{text}¦"), lang, Key::Enter).text,
            format!("{text}\n    ")
        );
    }
    assert_eq!(
        press("fn run<'a>() {¦", "rust", Key::Enter).text,
        "fn run<'a>() {\n    "
    );
}

#[test]
fn plain_text_labels_and_completed_lines_keep_indentation() {
    for (lang, source) in [
        ("", "  notes:¦"),
        ("markdown", "  text {¦"),
        ("c", "    label:¦"),
        ("cpp", "    public:¦"),
        ("rust", "    run();¦"),
        ("python", "    key = {'a': 1}¦"),
    ] {
        let expected = source.replace('¦', "") + "\n" + leading(source);
        assert_eq!(press(source, lang, Key::Enter).text, expected);
    }
}

#[test]
fn selection_crlf_unicode_and_undo_redo() {
    assert_eq!(
        press("fn run() {¦}\r\n", "rust", Key::Enter).text,
        "fn run() {\r\n    \r\n}\r\n"
    );
    let mut edit = press("fn café() {¦}", "rust", Key::Enter);
    let after = edit.text.clone();
    edit.undo();
    assert_eq!(edit.text, "fn café() {}");
    assert_eq!(edit.focus, "fn café() {".len());
    edit.redo();
    assert_eq!(edit.text, after);
    assert_eq!(
        press("fn run() {\r\n    call();¦\r\n}", "rust", Key::Enter).text,
        "fn run() {\r\n    call();\r\n    \r\n}"
    );
    let mut edit = editor("fn run() {selected¦}");
    edit.anchor = "fn run() {".len();
    plan(&edit, Some("rust"), &event(Key::Enter))
        .unwrap()
        .apply(&mut edit);
    assert_eq!(edit.text, "fn run() {\n    }");
}

#[test]
fn tab_shift_tab_and_modified_keys() {
    let mut close = editor("fn run() {\n    ¦");
    let ev = KeyEvent {
        key: Key::Text("}".into()),
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    };
    plan(&close, Some("rust"), &ev).unwrap().apply(&mut close);
    assert_eq!(close.text, "fn run() {\n}");
    assert_eq!(
        press("if ready:\n  pass\n¦", "python", Key::Tab).text,
        "if ready:\n  pass\n  "
    );
    let mut edit = editor("\t¦");
    let mut ev = event(Key::Tab);
    ev.mods.shift = true;
    plan(&edit, Some("go"), &ev).unwrap().apply(&mut edit);
    assert_eq!(edit.text, "");
    for ev in [
        KeyEvent {
            key: Key::Enter,
            mods: Mods {
                shift: true,
                ..Mods::default()
            },
        },
        KeyEvent {
            key: Key::Enter,
            mods: Mods {
                ctrl: true,
                ..Mods::default()
            },
        },
        KeyEvent {
            key: Key::Tab,
            mods: Mods {
                cmd: true,
                ..Mods::default()
            },
        },
    ] {
        assert!(plan(&editor("fn run() {¦}"), Some("rust"), &ev).is_none());
    }
}

#[test]
fn large_unicode_documents_keep_lookbehind_bounded() {
    let source = format!("{}\nfn run() {{¦}}", "é".repeat(100_000));
    assert!(
        press(&source, "rust", Key::Enter)
            .text
            .ends_with("fn run() {\n    \n}")
    );
}

#[test]
fn notebook_cells_use_metadata_and_persist_the_indented_source() {
    for (cell_lang, notebook_lang, source, expected) in [
        ("rust", "python", "fn run() {", "fn run() {\n    "),
        ("c++", "python", "class Widget {", "class Widget {\n    "),
        (
            "javascript",
            "python",
            "function run() {",
            "function run() {\n  ",
        ),
        ("", "python3", "def run():", "def run():\n    "),
        ("", "go", "func main() {", "func main() {\n\t"),
    ] {
        let mut doc = serde_json::json!({"nbformat":4,"metadata":{"language_info":{"name":notebook_lang}},
            "cells":[{"cell_type":"code","metadata":{},"source":source,"outputs":[],"execution_count":null}]});
        if !cell_lang.is_empty() {
            doc["cells"][0]["metadata"]["vscode"]["languageId"] = cell_lang.into();
        }
        let mut buffer = super::super::Buffer::open("test.ipynb", &doc.to_string(), "v1");
        assert!(cell_key(&mut buffer, 0, &event(Key::Enter)));
        assert!(buffer.dirty);
        let saved: serde_json::Value = serde_json::from_str(&buffer.edit.text).unwrap();
        assert_eq!(
            saved["cells"][0]["source"], expected,
            "{cell_lang} / {notebook_lang}"
        );
        assert_eq!(buffer.book.as_ref().unwrap().cells[0].text, expected);
        assert!(!cell_key(
            &mut buffer,
            0,
            &KeyEvent {
                key: Key::Enter,
                mods: Mods {
                    shift: true,
                    ..Mods::default()
                }
            }
        ));
        buffer.book.as_mut().unwrap().doc["cells"][0]["cell_type"] = "markdown".into();
        assert!(!cell_key(&mut buffer, 0, &event(Key::Enter)));
    }
}

#[test]
fn browser_single_character_input_aligns_closers_without_rewriting_pastes() {
    for (open, close) in [("{", "}"), ("[", "]"), ("(", ")")] {
        let source = format!("fn run() {{\n    call{open}\n        ¦");
        let mut edit = editor(&source);
        let prior = before(&edit);
        edit.insert(close);
        after_input(&mut edit, prior, Some("rust"));
        assert!(edit.text.ends_with(&format!("\n    {close}")));
        let prior = before(&edit);
        edit.insert("\n        }");
        let pasted = edit.text.clone();
        after_input(&mut edit, prior, Some("rust"));
        assert_eq!(edit.text, pasted);
    }
}
