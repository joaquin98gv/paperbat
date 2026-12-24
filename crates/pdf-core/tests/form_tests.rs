//! Forms made here must be fillable, and their fields removable.

use pdf_core::*;
use std::collections::HashMap;
use std::path::PathBuf;

fn dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("quinti_form_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn spec(kind: FormFieldKind, name: &str, y: f32, options: &[&str]) -> FormFieldSpec {
    FormFieldSpec {
        kind,
        name: name.into(),
        page: 1,
        rect: NormalizedRect {
            x: 0.1,
            y,
            width: 0.4,
            height: 0.08,
        },
        options: options.iter().map(|o| o.to_string()).collect(),
        required: false,
    }
}

#[test]
fn a_form_can_be_made_filled_and_undone() {
    let dir = dir("make");
    let file = dir.join("a.pdf");
    create_sample_pdf(&file, 2).unwrap();
    let before = extract_text(&file, None).unwrap();
    let fields = [
        spec(FormFieldKind::Text, "Nombre", 0.2, &[]),
        spec(FormFieldKind::Paragraph, "Dirección", 0.3, &[]),
        spec(FormFieldKind::Checkbox, "Acepta", 0.4, &[]),
        spec(
            FormFieldKind::Radio,
            "Turno",
            0.5,
            &["Mañana", "Tarde", "", "Noche larga"],
        ),
        spec(FormFieldKind::Dropdown, "Ciudad", 0.6, &["La Paz", "Sucre"]),
    ];
    for field in &fields {
        add_form_field(&file, field, &file).unwrap();
    }
    let list = list_form_fields(&file).unwrap();
    assert_eq!(list.len(), 5);
    assert!(list.iter().all(|f| f.page_number == Some(1)));
    let labels: Vec<&str> = list[3].options.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(labels, ["Mañana", "Tarde", "Noche larga"]);
    assert_eq!(list[3].options[1].value, "Tarde");
    assert_eq!(list[4].options[0].label, "La Paz");
    assert!(extract_text(&file, None).unwrap().contains("Noche larga"));

    let values = HashMap::from([
        ("Nombre".to_string(), "Íñigo".to_string()),
        ("Acepta".to_string(), "true".to_string()),
        ("Turno".to_string(), "Tarde".to_string()),
        ("Ciudad".to_string(), "Sucre".to_string()),
    ]);
    let empty = render_page_png(&file, 1, 1.0).unwrap().png_bytes;
    let filled = dir.join("filled.pdf");
    assert_eq!(fill_form_fields(&file, &values, &filled).unwrap(), 4);
    let list = list_form_fields(&filled).unwrap();
    let value = |name: &str| list.iter().find(|f| f.name == name).unwrap().value.clone();
    assert_eq!(value("Nombre"), "Íñigo");
    assert_eq!(value("Acepta"), "Yes");
    assert_eq!(value("Turno"), "Tarde");
    assert_ne!(empty, render_page_png(&filled, 1, 1.0).unwrap().png_bytes);

    for field in &fields {
        delete_form_field(&file, &field.name, &file).unwrap();
    }
    assert!(list_form_fields(&file).unwrap().is_empty());
    assert_eq!(extract_text(&file, None).unwrap(), before);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn wrong_fields_are_refused() {
    let dir = dir("wrong");
    let file = dir.join("a.pdf");
    create_sample_pdf(&file, 1).unwrap();
    let add = |spec: &FormFieldSpec| add_form_field(&file, spec, &file);
    add(&spec(FormFieldKind::Text, "Uno", 0.2, &[])).unwrap();
    assert!(add(&spec(FormFieldKind::Text, " Uno ", 0.3, &[])).is_err());
    assert!(add(&spec(FormFieldKind::Text, "", 0.3, &[])).is_err());
    assert!(add(&spec(FormFieldKind::Text, "a.b", 0.3, &[])).is_err());
    assert!(add(&spec(FormFieldKind::Radio, "Dos", 0.3, &["sola"])).is_err());
    let mut far = spec(FormFieldKind::Text, "Tres", 0.3, &[]);
    far.page = 9;
    assert!(add(&far).is_err());
    assert!(delete_form_field(&file, "nada", &file).is_err());
    std::fs::remove_dir_all(dir).ok();
}
