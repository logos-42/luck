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

#[test]
fn app_supports_components_and_maps() {
    let src = r#"
app "Components" {
  state m = map_new()
  state items = ["a"]
  component "Card" { text("Card") }
  screen "home" {
    column {
      component("Card")
      button("Add", "add")
      button("About", "navigate:about")
    }
  }
  screen "about" { text("About") }
  fn add() {
    items = append(items, "b")
    m = map_set(m, "k", "v")
  }
}
"#;
    let app = luck::app::parse_app(src).unwrap();
    assert_eq!(app.components.len(), 1);
    luck::app::validate_app(&app).unwrap();
    let html = luck::app::build_app_html(src).unwrap();
    assert!(html.contains("Content-Security-Policy"));
    let dir = std::env::temp_dir().join(format!("luck_app_comp_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    luck::app::build_app_file_from_source(src, dir.to_str().unwrap()).unwrap();
    let js = fs::read_to_string(dir.join("app.js")).unwrap();
    assert!(js.contains("__rt.map_set"));
    assert!(js.contains("__ui.fragment"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn app_validation_catches_bad_references() {
    let err = luck::app::build_app_html(r#"app "x" { screen "home" { button("Go", "missing") } }"#)
        .unwrap_err();
    assert!(err.contains("button handler"), "{err}");
    let err = luck::app::build_app_html(r#"app "x" { screen "home" { button("Go", "navigate:nope") } }"#)
        .unwrap_err();
    assert!(err.contains("navigate target"), "{err}");
    let err = luck::app::build_app_html(r#"app "x" { screen "home" { list("missing") } }"#)
        .unwrap_err();
    assert!(err.contains("list state"), "{err}");
}
