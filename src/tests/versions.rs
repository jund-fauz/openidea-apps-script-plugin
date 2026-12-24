use crate::versions::{
    Dependency, Problem, clasp_script_id, difference, entered_script_id, failure, parse, parse_versions, with_library, with_version,
};

fn manifest(entry: &str) -> String {
    format!("{{\n  \"timeZone\": \"Asia/Jakarta\",\n  \"dependencies\": {{\n    \"libraries\": [{entry}]\n  }}\n}}")
}

fn library(version: Option<u32>) -> Dependency {
    Dependency { name: "MASTER".into(), script_id: "1a".into(), version }
}

#[test]
fn libraries_are_read() {
    let read = |rest: &str| parse(&manifest(&format!(r#"{{"userSymbol":"MASTER","libraryId":"1a"{rest}}}"#)));
    assert_eq!(read(r#","version":"57","developmentMode":false"#), [library(Some(57))]);
    assert_eq!(read(r#","version":57"#), [library(Some(57))]);
    for head in [r#","version":"57","developmentMode":true"#, r#","version":"0""#, ""] {
        assert_eq!(read(head), [library(None)], "{head}");
    }
    assert!(parse(&manifest(r#"{"userSymbol":"A","libraryId":"../x"}, {"libraryId":"1a"}"#)).is_empty());
    assert!(parse("{").is_empty() && parse("{}").is_empty());
}

#[test]
fn only_the_version_changes() {
    let other = r#"{ "userSymbol": "OTHER", "libraryId": "2b", "version": "3" }"#;
    let text = manifest(&format!(
        "{other}, {{\n      \"userSymbol\": \"MASTER\",\n      \"version\": \"57\",\n      \"libraryId\": \"1a\",\n      \"developmentMode\": true\n    }}"
    ));
    let changed = with_version(&text, "MASTER", Some(60)).unwrap();
    assert_eq!(changed, text.replace("\"57\"", "\"60\"").replace("true", "false"));
    let head = with_version(&changed, "MASTER", None).unwrap();
    assert_eq!(head, text.replace("\"57\"", "\"0\""));
    assert_eq!(with_version(&text, "MISSING", Some(1)), None);
}

#[test]
fn missing_properties_are_added() {
    let text = manifest("{\n      \"userSymbol\": \"MASTER\",\n      \"libraryId\": \"1a\"\n    }");
    let changed = with_version(&text, "MASTER", Some(5)).unwrap();
    assert!(changed.contains("{\n      \"developmentMode\": false,\n      \"version\": \"5\",\n      \"userSymbol\""), "{changed}");
}

#[test]
fn only_the_difference_is_edited() {
    for (old, new, edited) in [
        ("{ é: 57 }", "{ é: 58 }", "8"),
        ("a\nbb\nc", "a\nb\nc", ""),
        ("same", "same", ""),
        ("aa", "aaa", "a"),
        ("ab", "xy", "xy"),
        ("57,\n x", "0,\n x", "0"),
    ] {
        let edit = difference(old, new);
        assert_eq!(edit.text, edited, "{old}");
        let at = |p| openidea_plugin::text::offset(old, p).unwrap();
        assert_eq!(format!("{}{edited}{}", &old[..at(edit.range.start)], &old[at(edit.range.end)..]), new);
    }
}

#[test]
fn answers_of_clasp_are_understood() {
    let versions = parse_versions(r#"[{"versionNumber":1,"description":"a"},{"versionNumber":3}]"#).unwrap();
    assert_eq!(versions.iter().map(|v| (v.number, v.description.as_str())).collect::<Vec<_>>(), [(3, ""), (1, "a")]);
    assert!(parse_versions("oops").is_err());
    assert_eq!(failure("Error: invalid_grant"), Problem::NotLoggedIn);
    assert_eq!(failure("User has not enabled the Apps Script API. Enable it"), Problem::ApiDisabled);
    assert_eq!(failure("error: unknown option '--json'"), Problem::Outdated);
    assert_eq!(failure("first\nlast line\n"), Problem::Failed("last line".into()));
    assert_eq!(failure(" "), Problem::Failed("clasp failed".into()));
}

#[test]
fn a_library_is_added_with_the_formatting_of_the_manifest() {
    let entry = |indent: &str| {
        let lines = [
            "{", "  \"userSymbol\": \"MASTER\",", "  \"version\": \"57\",", "  \"libraryId\": \"1a\",",
            "  \"developmentMode\": false", "}",
        ];
        lines.join(&format!("\n{indent}"))
    };
    let add = |text: &str| with_library(text, &library(Some(57))).unwrap();
    // no dependencies, none of them libraries, an empty list, and one with others
    assert_eq!(
        add("{\n  \"timeZone\": \"a, }\\\"\"\n}\n"),
        format!("{{\n  \"timeZone\": \"a, }}\\\"\",\n  \"dependencies\": {{\n    \"libraries\": [\n      {}\n    ]\n  }}\n}}\n", entry("      "))
    );
    assert_eq!(
        add("{\n  \"dependencies\": {}\n}"),
        format!("{{\n  \"dependencies\": {{\n    \"libraries\": [\n      {}\n    ]\n  }}\n}}", entry("      "))
    );
    let services = "{\n  \"dependencies\": {\n    \"enabledAdvancedServices\": [{ \"userSymbol\": \"Drive\" }]\n  }\n}";
    assert_eq!(
        add(services),
        services.replace("}]\n", &format!("}}],\n    \"libraries\": [\n      {}\n    ]\n", entry("      ")))
    );
    assert_eq!(add(&manifest("")), manifest(&format!("\n      {}\n    ", entry("      "))));
    let other = "{ \"userSymbol\": \"OTHER\", \"libraryId\": \"2b\" }";
    assert_eq!(add(&manifest(other)), manifest(&format!("{other}, {}", entry("    "))));
    let own_line = format!("\n      {other}\n    ");
    assert_eq!(add(&manifest(&own_line)), manifest(&format!("\n      {other},\n      {}\n    ", entry("      "))));
}

#[test]
fn a_library_is_added_to_any_valid_manifest() {
    let compact = with_library("{}", &library(None)).unwrap();
    assert_eq!(
        compact,
        r#"{"dependencies": {"libraries": [{"userSymbol": "MASTER","version": "0","libraryId": "1a","developmentMode": true}]}}"#
    );
    let windows = with_library("\u{feff}{\r\n\t\"a\": 1\r\n}", &library(Some(5))).unwrap();
    assert!(windows.contains("\r\n\t\"dependencies\": {\r\n\t\t\"libraries\": ["), "{windows}");
    assert_eq!(windows.matches('\n').count(), windows.matches("\r\n").count());
    for refused in ["{", "[]", r#"{"dependencies": 1}"#, r#"{"dependencies": {"libraries": null}}"#, &compact] {
        assert_eq!(with_library(refused, &library(Some(5))), None, "{refused}");
    }
}

#[test]
fn script_ids_are_found_in_addresses() {
    let id = "1abcDEF_ghi-jklMNOpqrstu";
    for text in [
        format!(" {id} "),
        format!("https://script.google.com/home/projects/{id}/edit"),
        format!("https://script.google.com/u/0/home/projects/{id}/edit?pli=1"),
        format!("https://script.google.com/d/{id}/edit"),
        format!("https://script.google.com/macros/library/d/{id}/57"),
    ] {
        assert_eq!(entered_script_id(&text).as_deref(), Some(id), "{text}");
    }
    for text in ["", "MASTER", "../../etc/passwd/and/more", "https://example.com/", "--help-me-with-this-one"] {
        assert_eq!(entered_script_id(text), None, "{text}");
    }
    assert_eq!(clasp_script_id(r#"{"scriptId":"1a","rootDir":"src"}"#).as_deref(), Some("1a"));
}
