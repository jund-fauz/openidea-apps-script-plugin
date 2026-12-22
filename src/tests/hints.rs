use super::Fixture;
use crate::hints;

const MASTER: &str = "var All = 'ALL', Monthly = 'MONTHLY', Daily = 'DAILY', Cabang = initArray(['JKT', 'SMG', 'SBY'])
function initArray(array) {}
function range(from, until) {}
function createRequest(title, sheet, options) {}";

/// Each label as `line it is above -> label`.
fn check(text: &str, expected: &[&str]) {
    let labels = Fixture::master(MASTER).check(text, |w| {
        let mut out = Vec::new();
        for hint in hints::find(w) {
            let line = w.file.position(hint.offset).line as usize;
            let line = text.lines().nth(line).unwrap().trim();
            out.extend(hint.labels.iter().map(|l| format!("{line} -> {l}")));
        }
        out
    });
    assert_eq!(labels, expected, "{text}");
}

fn check_sheet(before: &str, arguments: &str, expected: Option<&str>) {
    let text = format!("{before}\nfunction run() {{\n  MASTER.createRequest('A', {arguments})\n}}");
    let sheet = expected.map(|e| format!("function run() {{ -> Sheet: {e}"));
    let mut all = vec!["function run() { -> Spreadsheet: A"];
    all.extend(sheet.as_deref());
    check(&text, &all);
}

#[test]
fn literal_above_the_function_after_its_jsdoc() {
    check(
        "/**\n * Doc\n */\nfunction run() {\n  MASTER.createRequest('RU LM || MASTER 2026', 'A').run()\n}",
        &["function run() { -> Spreadsheet: RU LM || MASTER 2026", "function run() { -> Sheet: A"],
    );
}

#[test]
fn templates_keep_runtime_values() {
    check(
        "const { createRequest } = MASTER
const YEAR = 2026, KIND = 'REKAP'
function run() {
  brands.forEach(brand => {
    const title = `${KIND} ${ brand } ${today.year}`
    createRequest(title)
  })
}
const arrow = () => createRequest('KU ' + today.month)",
        &[
            "function run() { -> Spreadsheet: REKAP {brand} {today.year}",
            "const arrow = () => createRequest('KU ' + today.month) -> Spreadsheet: KU {today.month}",
        ],
    );
}

#[test]
fn parameters_use_the_callers() {
    check(
        "function all() {
  apply('A', 1)
  apply(`B ${x}`)
  apply('C')
  apply('D')
}
function apply(title, row) {
  const request = MASTER.createRequest(title)
}",
        &["function apply(title, row) { -> Spreadsheet: A, B {x}, C, +1 more"],
    );
}

#[test]
fn id_from_name_and_reassigned_variable() {
    check(
        "function byName() { MASTER.createRequest(MASTER.getFileIdByName('MASTER DATA')) }
function generated() {
  let title, id
  title = 'ONE'
  id = generateSpreadsheet(title, '/folder')
  MASTER.createRequest(id)
  title = 'TWO'
}",
        &[
            "function byName() { MASTER.createRequest(MASTER.getFileIdByName('MASTER DATA')) } -> Spreadsheet: MASTER DATA",
            "function generated() { -> Spreadsheet: ONE, TWO",
        ],
    );
}

#[test]
fn active_spreadsheet() {
    check(
        "function a() { MASTER.createRequest(null) }\nfunction b() { MASTER.createRequest() }",
        &[
            "function a() { MASTER.createRequest(null) } -> Spreadsheet: (active)",
            "function b() { MASTER.createRequest() } -> Spreadsheet: (active)",
        ],
    );
}

#[test]
fn unknown_names_have_no_label() {
    check(
        "function onInput(e) {
  const { spreadsheetId } = MASTER.getRemoteEventDetail(e)
  MASTER.createRequest(spreadsheetId)
}
function byId() { MASTER.createRequest('1AbCdEfGhIjKlMnOpQrStUvWxYz0123456789_-AbCdE') }
function recursive(title) { recursive(title); MASTER.createRequest(title) }
function other() { MASTER.somethingElse('A') }",
        &[],
    );
}

#[test]
fn sheet_names() {
    check_sheet("", "'DATA'", Some("DATA"));
    check_sheet("", "['1', 'LAKU']", Some("1, LAKU"));
    check_sheet("", "'DATA, REKAP'", Some("DATA, REKAP"));
    check_sheet("", "1", Some("1"));
    check_sheet("", "today.shortMonth", Some("{today.shortMonth}"));
    check_sheet("", "null", None);
    check_sheet("const { sheet } = other()", "sheet", None);
    let long = "LONG NAME ".repeat(12) + "END";
    check_sheet("", &format!("'{long}'"), Some(&long));
}

#[test]
fn sheet_constants_show_their_value() {
    check_sheet("", "MASTER.Monthly", Some("JAN, FEB, MAR, APR, MEI, JUN, JUL, AGS, SEP, OKT, NOV, DES"));
    check_sheet("const { Daily } = MASTER", "Daily", Some("1-31"));
    check_sheet("", "MASTER.All", Some("ALL"));
    check_sheet("", "MASTER.Cabang", Some("JKT, SMG, SBY"));
    check_sheet("const OWN = 'X'", "[...MASTER.Cabang, OWN]", Some("JKT, SMG, SBY, X"));
    check_sheet("", "MASTER.range(21, 31).join(', ')", Some("21-31"));
}

#[test]
fn except() {
    let months = "FEB, MAR, APR, MEI, JUN, JUL, AGS, SEP, OKT, NOV";
    check_sheet("", "MASTER.Monthly, { except: 'JAN, DES' }", Some(months));
    check_sheet("", "MASTER.Daily, { except: ['5', 6] }", Some("1-4, 7-31"));
    check_sheet("", "MASTER.All, { except: MASTER.initArray(['X', 'Y']) }", Some("ALL except X, Y"));
    check_sheet("const options = { except: 'SMG' }", "MASTER.Cabang, options", Some("JKT, SBY"));
    let open = Some("JKT, SMG, SBY except {today.shortMonth}");
    check_sheet("", "MASTER.Cabang, { except: today.shortMonth }", open);
    check_sheet("", "['X'], { except: 'X' }", Some("(none)"));
    check_sheet("", "['X'], { except: 'Y' }", Some("X"));
}

#[test]
fn except_on_destructured_and_commented_out() {
    check(
        "const { createRequest, Monthly } = MASTER
function edit() {
  const request = createRequest(
      `MASTER BUYBACK`,
      Monthly,
    {except: 'NOV, DES'}
  )
}",
        &[
            "function edit() { -> Spreadsheet: MASTER BUYBACK",
            "function edit() { -> Sheet: JAN, FEB, MAR, APR, MEI, JUN, JUL, AGS, SEP, OKT",
        ],
    );
    check(
        "const { createRequest } = MASTER
function edit() {
  const request = createRequest(
    `MASTER KARGO`,
    'TERIMA',
    // {except: 'DATA, TERIMA'}
  )
}",
        &["function edit() { -> Spreadsheet: MASTER KARGO", "function edit() { -> Sheet: TERIMA"],
    );
}

#[test]
fn a_reassigned_sheet_keeps_its_source() {
    check(
        "function run() {
  let sheets = ['A', 'B']
  MASTER.createRequest(null, sheets)
  sheets = sheets.filter(sheet => sheet)
}",
        &["function run() { -> Spreadsheet: (active)", "function run() { -> Sheet: A, B"],
    );
}

#[test]
fn methods_are_named_by_their_key() {
    check(
        "class Job {\n  run() { MASTER.createRequest('A') }\n}\nconst job = {\n  go: () => MASTER.createRequest('B')\n}",
        &[
            "run() { MASTER.createRequest('A') } -> Spreadsheet: A",
            "go: () => MASTER.createRequest('B') -> Spreadsheet: B",
        ],
    );
}

// What follows was read off the original plugin, run on the same code.

#[test]
fn values_as_written() {
    check(
        "const cfg = { title: 'CFG' }
const sheets = ['A', 'B']
function a() { MASTER.createRequest(cfg.title, sheets[0]) }
function b() { MASTER.createRequest('b', 0x10) }
function c() { MASTER.createRequest('c', [1.50, 2]) }
function d() { MASTER.createRequest(`d ${0x10}`) }",
        &[
            "function b() { MASTER.createRequest('b', 0x10) } -> Spreadsheet: b",
            "function b() { MASTER.createRequest('b', 0x10) } -> Sheet: 0x10",
            "function c() { MASTER.createRequest('c', [1.50, 2]) } -> Spreadsheet: c",
            "function c() { MASTER.createRequest('c', [1.50, 2]) } -> Sheet: 1.50, 2",
            "function d() { MASTER.createRequest(`d ${0x10}`) } -> Spreadsheet: d 0x10",
        ],
    );
}

#[test]
fn assigned_functions_have_a_name() {
    check(
        "foo.bar = function () { createRequest('A') }\nbaz = () => createRequest('B')",
        &[
            "foo.bar = function () { createRequest('A') } -> Spreadsheet: A",
            "baz = () => createRequest('B') -> Spreadsheet: B",
        ],
    );
}

#[test]
fn parameters_of_methods_use_the_callers() {
    check(
        "class K {
  run(title) { createRequest(title) }
  static make(title) { createRequest(title) }
  arrow = title => createRequest(title)
  go() { this.run('via this'); this.arrow('via arrow') }
}
K.make('static')
new K().run('instance')
const job = {
  go(title) { createRequest(title) },
  all() { this.go('obj this') }
}
job.go('obj')",
        &[
            "run(title) { createRequest(title) } -> Spreadsheet: via this, instance",
            "static make(title) { createRequest(title) } -> Spreadsheet: static",
            "arrow = title => createRequest(title) -> Spreadsheet: via arrow",
            "go(title) { createRequest(title) }, -> Spreadsheet: obj this, obj",
        ],
    );
}

#[test]
fn values_are_in_source_order() {
    check(
        "function apply(title) { createRequest(title); return title }
apply(apply('inner') + 'outer')
apply(apply('in2'))
function multi() {
  let t = 'one'
  t = 'two'
  t += 'no'
  createRequest(t)
  t = 'three'
}",
        &[
            "function apply(title) { createRequest(title); return title } -> Spreadsheet: {apply('inner')}outer, inner, in2",
            "function multi() { -> Spreadsheet: one, two, three",
        ],
    );
}
