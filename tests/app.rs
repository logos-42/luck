use std::fs;

#[test]
fn app_parser_and_production_files() {
    let src = fs::read_to_string("examples/app/todo.lk").unwrap();
    let app = luck::app::parse_app(&src).unwrap();
    assert_eq!(app.name, "Luck Todo");
    assert_eq!(app.states.len(), 1);
    assert_eq!(app.screens.len(), 2);

    let html = luck::app::build_app_html(&src).unwrap();
    assert!(html.contains("<title>Luck Todo</title>"));
    assert!(html.contains("<script src=\"./app.js\" defer></script>"));
    assert!(html.contains("rel=\"manifest\""));
    assert!(html.contains("Content-Security-Policy"));
    assert!(html.contains("id=\"error\""));

    let dir = std::env::temp_dir().join(format!("luck_app_prod_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    luck::app::build_app_file("examples/app/todo.lk", dir.to_str().unwrap()).unwrap();
    for f in ["index.html", "app.js", "styles.css", "manifest.webmanifest", "sw.js", "icon-192.png", "icon-512.png"] {
        assert!(dir.join(f).exists(), "missing {f}");
    }
    let js = fs::read_to_string(dir.join("app.js")).unwrap();
    assert!(js.contains("var items ="));
    assert!(js.contains("const __screens ="));
    assert!(js.contains("async function add"));
    assert!(js.contains("__ui.button"));
    assert!(js.contains("navigator.serviceWorker.register"));
    let manifest = fs::read_to_string(dir.join("manifest.webmanifest")).unwrap();
    assert!(manifest.contains("\"display\": \"standalone\""));
    let sw = fs::read_to_string(dir.join("sw.js")).unwrap();
    assert!(sw.contains("caches.open"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn app_parser_rejects_missing_screen_and_unknown_ui() {
    let err = luck::app::parse_app(r#"app "x" { state a = 1 }"#).unwrap_err();
    assert!(err.contains("at least one screen"), "{err}");

    let err = luck::app::build_app_html(r#"app "x" { screen "home" { bogus() } }"#)
        .unwrap_err();
    assert!(err.contains("unknown UI node"), "{err}");
}
