use crate::versions::{Dependency, Problem, difference, failure, parse, parse_versions, with_version};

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
