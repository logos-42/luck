use std::fs;

#[test]
fn app_parser_and_html_build() {
    let src = fs::read_to_string("examples/app/todo.lk").unwrap();
    let app = luck::app::parse_app(&src).unwrap();
    assert_eq!(app.name, "Luck Todo");
    assert_eq!(app.states.len(), 1);
    assert_eq!(app.screens.len(), 2);
    let html = luck::app::build_app_html(&src).unwrap();
    assert!(html.contains("<title>Luck Todo</title>"));
    assert!(html.contains("var items ="));
    assert!(html.contains("const __screens ="));
    assert!(html.contains("__ui.button"));
    assert!(html.contains("__render();"));
}

#[test]
fn app_parser_rejects_missing_screen_and_unknown_ui() {
    let err = luck::app::parse_app(r#"app "x" { state a = 1 }"#).unwrap_err();
    assert!(err.contains("at least one screen"), "{err}");

    let err = luck::app::build_app_html(r#"app "x" { screen "home" { bogus() } }"#)
        .unwrap_err();
    assert!(err.contains("unknown UI node"), "{err}");
}
