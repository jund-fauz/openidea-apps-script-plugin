use super::{Fixture, marked};
use crate::checks;

const ENUMS: &str = "/**
 * @param {Left|Right} side
 * @return {Left|Right}
 */
function flip(side) { return side === 'Left' ? 'Right' : 'Left' }

var PasteNormal = 'PASTE_NORMAL', PasteFormat = 'PASTE_FORMAT', Raw = 'RAW',
  Sheet = 'SHEET', Range = 'RANGE', RangeAndSheet = `${Range}&${Sheet}`
/** @param {PasteNormal|PasteFormat} type */
function paste(type) { return type }";

pub const REQUESTS: &str = "/** @template T */
class MLArray extends Array {
  /**
   * @template U
   * @param {function(T, number, MLArray<T>): U} callback
   * @return {MLArray<U>}
   */
  map(callback) { return super.map(callback) }
}
class Manipulation {
  /**
   * @param {Schema.Request} array
   * @return {Manipulation}
   */
  addRequests(...array) {
    array = array.lazyFlat()
    return this
  }
  /**
   * @param {Schema.Request} array
   * @return {Manipulation}
   */
  addEach(...array) {
    const inner = array => array.flat()
    return this
  }
  /**
   * @param {GoogleAppsScript.Sheets.Schema.Request} array
   * @return {Manipulation}
   */
  addSheetRequests(...array) {
    array = array.lazyFlat()
    return this
  }
  /** @return {GoogleAppsScript.Sheets.Schema.Spreadsheet} */
  get() { return {} }
  /** @param {Object} items */
  obj(...items) { return items.flat() }
  /** @param {object} items */
  lower(...items) { return items.flat() }
  /** @param {*} items */
  anyType(...items) { return items.flat() }
  /** @param {Object<string, number>} items */
  dict(...items) { return items.flat() }
  /** @param {Schema.Empty} items */
  empty(...items) { return items.flat() }
  /** @param {string|Schema.Request} items */
  mixed(...items) { return items.flat() }
  /** @param {Missing.Thing} items */
  unresolved(...items) { return items.flat() }
  /**
   * @param {string} name
   * @param {Schema.Request} items
   */
  named(name, ...items) { return flat(items) }
  /**
   * @template T
   * @param {T} items
   * @return {T}
   */
  generic(...items) { return items.flat()[0] }
}
/** @return {Manipulation} */
function createRequest() { return new Manipulation() }";

const SCHEMA: &str = "declare namespace Schema {
  interface Empty {}
  interface Range { sheetId?: number | undefined; title?: string | undefined }
  interface AddRange { range?: Range | undefined }
  interface Request { addRange?: AddRange | undefined; deleteRange?: Range | undefined }
}
declare namespace GoogleAppsScript {
  namespace Sheets {
    namespace Schema {
      interface DeleteProtectedRangeRequest { protectedRangeId?: number | undefined }
      interface ProtectedRange { description?: string | undefined; protectedRangeId?: number | undefined }
      interface Sheet { protectedRanges?: Sheets.Schema.ProtectedRange[] | undefined }
      interface Spreadsheet { sheets?: Sheets.Schema.Sheet[] | undefined }
      interface Request {
        deleteProtectedRange?: Sheets.Schema.DeleteProtectedRangeRequest | undefined
      }
    }
  }
}";

pub fn requests() -> Fixture {
    Fixture::master(REQUESTS).with_types(SCHEMA)
}

pub fn request_text(call: &str) -> String {
    format!(
        "const {{ createRequest }} = MASTER
const prots = [1, 2]
/** @type {{MLArray<number>}} */
const mlProts = prots
const request = createRequest()
const sheetProts = request.get().sheets.flatMap(sheet => sheet.protectedRanges.filter(prot => prot?.description))
request.{call}"
    )
}

/// Each `[[marked]]` part must have the message at the same index, and nothing else one.
fn check_in(f: &Fixture, text: &str, messages: &[&str]) {
    let (text, marks) = marked(text);
    let found = f.check(&text, |w| {
        let ds = checks::diagnostics(w).into_iter();
        ds.map(|d| {
            let at = |p| openidea_plugin::text::offset(&text, p).unwrap();
            (text[at(d.range.start)..at(d.range.end)].to_owned(), d.message)
        })
        .collect::<Vec<_>>()
    });
    let expected: Vec<_> = marks.into_iter().zip(messages.iter().map(|m| (*m).to_owned())).collect();
    assert_eq!(found, expected, "{text}");
}

fn check(text: &str, messages: &[&str]) {
    check_in(&Fixture::master(ENUMS), text, messages);
}

#[test]
fn only_enum_values_can_be_passed() {
    check(
        "/** @param {MergeAll|MergeVertically|MergeHorizontally} mergeType */
function merge(mergeType) { return mergeType }

merge('MergeAll')
merge('MergeHorizontally')
merge([['MergeAcross']])",
        &["Argument type 'MergeAcross' is not assignable to parameter type 'MergeAll' | 'MergeVertically' | 'MergeHorizontally'"],
    );
}

#[test]
fn enum_values_behave_as_strings() {
    check(
        "/** @param {string} text */
function takesString(text) { return text }

/** @param {MergeAll|MergeVertically} other */
function takesEnum(other) { return other }

/**
 * @param {MergeAll|MergeVertically} mergeType
 * @return {MergeAll|MergeVertically}
 */
function merge(mergeType) {
  takesString(mergeType)
  takesEnum(mergeType)
  if (mergeType === 'MergeAll') return mergeType.toLowerCase() === 'mergeall' ? 'MergeAll' : mergeType
  return mergeType.length > 0 ? 'MergeVertically' : [['Merge']]
}",
        &["Returned expression type 'Merge' is not assignable to type 'MergeAll' | 'MergeVertically'"],
    );
}

#[test]
fn typedef_variables_and_mixed_unions() {
    check(
        "/** @typedef {Ascending|Descending} SortOrder */
class Range {}

/**
 * @param {SortOrder} order
 * @param {Range|Whole|null} target
 */
function sort(order, target) { return [order, target] }

sort('Ascending', new Range())
sort('Descending', 'Whole')
sort('Descending', null)
sort([['Random']], 'Whole')

/** @type {SortOrder} */
let order = 'Ascending'
order = [['Up']]
/** @type {On|Off} */
const flag = [['Maybe']]",
        &[
            "Argument type 'Random' is not assignable to parameter type 'Ascending' | 'Descending'",
            "Assigned expression type 'Up' is not assignable to type 'Ascending' | 'Descending'",
            "Initializer type 'Maybe' is not assignable to variable type 'On' | 'Off'",
        ],
    );
}

#[test]
fn a_single_unresolved_name_and_type_parameters_are_no_enum() {
    for ty in ["Unknown", "T|T[]|null", "Date|Map", "GoogleAppsScript.Base.Blob|null"] {
        check(&format!("/** @param {{{ty}}} value */\nfunction use(value) {{ return value }}\nuse('a')"), &[]);
    }
}

#[test]
fn library_functions_and_constants() {
    check(
        "const { flip, paste, PasteNormal, Raw } = MASTER
const side = flip('Left')
flip(side)
flip([['Up']])
paste(PasteNormal)
paste(MASTER.PasteFormat)
paste([[Raw]])",
        &[
            "Argument type 'Up' is not assignable to parameter type 'Left' | 'Right'",
            "Argument type 'RAW' is not assignable to parameter type 'PASTE_NORMAL' | 'PASTE_FORMAT'",
        ],
    );
}

#[test]
fn constants_stand_for_their_value() {
    check(
        "const Text = 'TEXT', Background = 'BACKGROUND', And = '&&', Or = '||', Other = 'OTHER'
/** @typedef {And|Or} Logic */

/**
 * @param {Text|Background} type
 * @param {{logic?: And|Or, other?: Logic}} options
 */
function setColor(type, options = {}) { return [type, options] }
/** @param {Other} type */
function single(type) { return type }

setColor(Text)
setColor('BACKGROUND', {logic: Or, other: And})
setColor([[Other]])
setColor([['Text']])
setColor(Text, {logic: [['XX']]})
single(Other)
single([['Nope']])",
        &[
            "Argument type 'OTHER' is not assignable to parameter type 'TEXT' | 'BACKGROUND'",
            "Argument type 'Text' is not assignable to parameter type 'TEXT' | 'BACKGROUND'",
            "Property type 'XX' is not assignable to type '&&' | '||'",
            "Argument type 'Nope' is not assignable to parameter type 'OTHER'",
        ],
    );
}

#[test]
fn constants_made_of_other_constants() {
    check(
        "const { RangeAndSheet } = MASTER
const Daily = 'DAILY', DailyHelper = `${Daily}_HELPER`, Unknown = `${Daily}_${new Date()}`
/** @param {{key?: Sheet|Range|RangeAndSheet}} options */
function values(options) { return options }
/** @param {Daily|DailyHelper} type */
function open(type) { return type }

values({key: RangeAndSheet})
values({key: MASTER.RangeAndSheet})
values({key: 'RANGE&SHEET'})
values({key: [['RANGE&']]})
open(DailyHelper)
open([['HELPER']])",
        &[
            "Property type 'RANGE&' is not assignable to type 'SHEET' | 'RANGE' | 'RANGE&SHEET'",
            "Argument type 'HELPER' is not assignable to parameter type 'DAILY' | 'DAILY_HELPER'",
        ],
    );
}

#[test]
fn keys_next_to_an_enum_key_are_checked_too() {
    check(
        "const PasteNormal = 'PASTE_NORMAL', PasteFormula = 'PASTE_FORMULA', Sheet = 'SHEET'
/** @typedef {PasteNormal|PasteFormula} PasteType */
class Request {
  /** @param {{pasteType?: PasteType, sourceSheet?: string, targets?: string[], deep?: {sheet?: string}}} options */
  copyPaste(options = {}) { return options }
}
const count = 5
new Request().copyPaste({pasteType: PasteFormula, sourceSheet: 'JAN', targets: ['A', 'B'], deep: {sheet: Sheet}})
new Request().copyPaste({pasteType: PasteFormula, sourceSheet: [[5]]})
new Request().copyPaste({sourceSheet: [[count]]})
new Request().copyPaste({pasteType: [[Sheet]], sourceSheet: [[true]]})
new Request().copyPaste({deep: {sheet: [[1]]}})",
        &[
            "Property type number is not assignable to type string",
            "Property type number is not assignable to type string",
            "Property type 'SHEET' is not assignable to type 'PASTE_NORMAL' | 'PASTE_FORMULA'",
            "Property type boolean is not assignable to type string",
            "Property type number is not assignable to type string",
        ],
    );
}

#[test]
fn constants_of_other_files() {
    let f = Fixture::master(ENUMS).with("Constants.js", "var Ascending = 'ASC',\n  Descending = 'DESC'");
    check_in(
        &f,
        "/** @param {Ascending|Descending} order */
function sort(order) { return order }
sort('ASC')
sort([['Ascending']])",
        &["Argument type 'Ascending' is not assignable to parameter type 'ASC' | 'DESC'"],
    );
}

#[test]
fn constants_in_options_of_flattened_rest_parameters() {
    check(
        "const And = '&&', Or = '||'
/** @param {string|{logic?: And|Or}} values */
function includes(...values) { return values.flat() }
includes('a', {logic: Or})",
        &[],
    );
}

fn problems(call: &str) -> Vec<String> {
    requests().check(&request_text(call), |w| checks::diagnostics(w).into_iter().map(|d| d.message).collect())
}

#[test]
fn flattened_parameters_accept_items_and_arrays_of_them() {
    for call in [
        "addRequests({ addRange: {} })",
        "addRequests([{ addRange: {} }])",
        "addRequests([[{ addRange: {} }]], { addRange: {} })",
        "addRequests(prots.map(prot => ({})))",
        "addRequests(prots.map(prot => ({ deleteRange: { sheetId: prot } })))",
        "addRequests(mlProts.map(prot => ({ deleteRange: { sheetId: prot } })))",
        "addRequests(prots.length ? prots.map(prot => ({ addRange: {} })) : { addRange: {} })",
        "named('a', { addRange: {} }, prots.map(prot => ({ addRange: {} })))",
        "obj({ a: 1 }, prots.map(prot => ({ a: 1 })))",
        "lower({ a: 1 }, prots.map(prot => ({ a: 1 })))",
        "anyType({ a: 1 }, prots.map(prot => ({ a: 1 })))",
        "dict({ a: 1 }, prots.map(prot => ({ a: 1 })))",
        "empty({ a: 1 }, prots.map(prot => ({ a: 1 })))",
        "mixed('a', ['b'], prots.map(prot => ({ addRange: {} })))",
        "unresolved({ a: 1 }, prots.map(prot => ({ a: 1 })))",
        "generic(prots, prots.map(prot => ({ other: 1 })))",
        "addSheetRequests(sheetProts.map(prot => ({ deleteProtectedRange: { protectedRangeId: prot.protectedRangeId } })))",
        "addSheetRequests({ deleteProtectedRange: { protectedRangeId: 1 } })",
        "addRequests({ addRange: {}, ['a' + 1]: 1 })",
        "addRequests(somethingUnknown(), ...prots)",
    ] {
        assert_eq!(problems(call), Vec::<String>::new(), "{call}");
    }
}

#[test]
fn flattened_parameters_report_wrong_items() {
    for call in [
        "addRequests({ addRange: 1 })",
        "addRequests(prots)",
        "addRequests(prots.map(prot => ({ addRange: 1 })))",
        "addRequests(prots.map(prot => ({ unknown: 1 })))",
        "addRequests(mlProts.map(prot => ({ addRange: 1 })))",
        "addRequests(mlProts)",
        "named('a', prots.map(prot => ({ addRange: 1 })))",
    ] {
        assert_eq!(problems(call).len(), 1, "{call}: {:?}", problems(call));
    }
    let message = "Argument type number[] is not assignable to parameter type Schema.Request | Schema.Request[]";
    assert_eq!(problems("addRequests(prots)"), [message]);
}

#[test]
fn flattened_parameters_report_unknown_keys() {
    for call in [
        "addRequests({ addRange: {}, bad: 1 })",
        "addRequests([{ addRange: {}, bad: 1 }])",
        "addRequests(prots.map(prot => ({ addRange: {}, bad: 1 })))",
        "addRequests(prots.map(prot => { return { addRange: {}, bad: 1 } }))",
        "addRequests(mlProts.map(prot => ({ addRange: {}, bad: 1 })))",
        "addRequests(prots.map(prot => ({ addRange: { range: { sheetId: 1, bad: 1 } } })))",
        "addRequests({ bad: 1 })",
    ] {
        assert_eq!(problems(call), ["Unknown key 'bad' in an object for parameter type Schema.Request"], "{call}");
    }
}

// What follows was read off the original plugin, run on the same code.

const ONOFF: &str = "/** @param {On|Off} o */
function onoff(o) {}
/** @param {{mode: On|Off, n: number}} o */
function required(o) {}
/** @param {(On|Off)[]} o */
function list(o) {}
/** @param {{mode?: On|Off}[]} o */
function objects(o) {}
/** @param {{mode?: On|Off, n?: string}} o */
function restObjects(...o) {}
/** @param {On|Off} o */
function restEnum(...o) {}
class Box {
  /** @type {On|Off} */
  mode = 'On'
  /** @param {On|Off} o */
  static make(o) {}
  /** @param {On|Off} o */
  set(o) {}
}";

fn check_onoff(text: &str, messages: &[&str]) {
    check_in(&Fixture::master(ONOFF), text, messages);
}

#[test]
fn missing_keys_and_lists() {
    let mode = "Property type 'X' is not assignable to type 'On' | 'Off'";
    let required = "parameter type {mode: ('On' | 'Off'), n: number}";
    check_onoff(
        "MASTER.required([[{mode: 'On'}]])
MASTER.required({mode: 'On', n: 1})
MASTER.required({mode: 'On', n: 1, extra: 2})
MASTER.required([[{}]])
MASTER.required({mode: [['X']]})
MASTER.list(['On'])
MASTER.list(['X'])
MASTER.list([])
MASTER.list([['On']])
MASTER.objects([{mode: 'On'}])
MASTER.objects([[{mode: 'On'}]])
MASTER.restObjects({mode: 'On'})
MASTER.restObjects({mode: [['X']], n: 1})
MASTER.restObjects({n: 1})
MASTER.restEnum('X')",
        &[
            &format!("Argument type {{mode: string}} is not assignable to {required}"),
            &format!("Argument type {{}} is not assignable to {required}"),
            mode,
            "Argument type 'On' is not assignable to parameter type ('On' | 'Off')[]",
            "Argument type {mode: string} is not assignable to parameter type {mode?: ('On' | 'Off')}[]",
            mode,
        ],
    );
    let nested = Fixture::master(ONOFF).check("MASTER.objects([{mode: 'X'}])", |w| {
        checks::diagnostics(w).into_iter().map(|d| d.message).collect::<Vec<_>>()
    });
    let whole = "Argument type [{mode: string}] is not assignable to parameter type {mode?: ('On' | 'Off')}[]";
    assert_eq!(nested, [whole, mode]);
}

#[test]
fn methods_and_fields() {
    check_onoff(
        "const { Box } = MASTER
Box.make([['X']])
new Box().set([['X']])
const box = new Box()
box.set([['X']])
box.mode = [['X']]
box.mode = 'On'
class Own {
  /** @type {On|Off} */
  mode = [['X']]
  /** @param {On|Off} o */
  constructor(o) { this.mode = [['Y']]; this.set([['Z']]) }
  /** @param {On|Off} o */
  set(o) {}
}
class Sub extends Own { run() { super.set([['Y']]) } }
function make() { return new Sub() }
make().set([['W']])
const obj = {
  /** @param {On|Off} o */
  go(o) { this.go([['X']]) }
}",
        &[
            "Argument type 'X' is not assignable to parameter type 'On' | 'Off'",
            "Argument type 'X' is not assignable to parameter type 'On' | 'Off'",
            "Argument type 'X' is not assignable to parameter type 'On' | 'Off'",
            "Assigned expression type 'X' is not assignable to type 'On' | 'Off'",
            "Initializer type 'X' is not assignable to variable type 'On' | 'Off'",
            "Assigned expression type 'Y' is not assignable to type 'On' | 'Off'",
            "Argument type 'Z' is not assignable to parameter type 'On' | 'Off'",
            "Argument type 'Y' is not assignable to parameter type 'On' | 'Off'",
            "Argument type 'W' is not assignable to parameter type 'On' | 'Off'",
            "Argument type 'X' is not assignable to parameter type 'On' | 'Off'",
        ],
    );
}

#[test]
fn defaults_and_null() {
    check_onoff(
        "/** @param {On|Off} o */
function f(o = [['X']]) { o = [['Y']]; o = 'On' }
/** @param {{mode?: On|Off}} o */
function g(o = {mode: [['X']]}) {}
/** @param {{mode?: On|Off}} o */
function h({ mode = [['X']] } = {}) {}
f([[null]])
f(undefined)
f()
/** @type {On|Off|null} */
let y = null
/** @param {{a?: On|Off, s?: string, l?: string[], u?: string|null}} o */
function k(o) {}
k({a: [[null]], s: [[null]], l: null, u: null})",
        &[
            "Initializer type 'X' is not assignable to variable type 'On' | 'Off'",
            "Assigned expression type 'Y' is not assignable to type 'On' | 'Off'",
            "Property type 'X' is not assignable to type 'On' | 'Off'",
            "Initializer type 'X' is not assignable to variable type 'On' | 'Off'",
            "Argument type null is not assignable to parameter type 'On' | 'Off'",
            "Property type null is not assignable to type 'On' | 'Off'",
            "Property type null is not assignable to type string",
        ],
    );
}

#[test]
fn a_value_that_may_fit_is_not_reported() {
    check_onoff(
        "const { onoff } = MASTER
/** @param {string} s */
function a(s) { onoff(s) }
/** @param {On|Off|Auto} s */
function c(s) { if (s === 'Auto') return; onoff(s) }
/** @param {Auto|Other} s */
function d(s) { onoff([[s]]) }
/** @param {number|On} s */
function e(s) { onoff(s) }
onoff('On' + 1)
onoff([[1]])
onoff([[{}]])
onoff([[[]]])
onoff([[!x]])",
        &[
            "Argument type 'Auto' | 'Other' is not assignable to parameter type 'On' | 'Off'",
            "Argument type number is not assignable to parameter type 'On' | 'Off'",
            "Argument type {} is not assignable to parameter type 'On' | 'Off'",
            "Argument type any[] is not assignable to parameter type 'On' | 'Off'",
            "Argument type boolean is not assignable to parameter type 'On' | 'Off'",
        ],
    );
}

#[test]
fn typedefs_with_optional_properties() {
    let whole = "is not assignable to parameter type {mode: ('On' | 'Off'), n?: number}";
    check_onoff(
        "/**
 * @typedef {Object} Opts
 * @property {On|Off} mode
 * @property {number} [n]
 */
/** @param {Opts} o */
function f(o) {}
f({mode: 'On', zz: 'a'})
f([[{n: 1}]])
f({mode: 'On', n: [['a']]})",
        &[
            &format!("Argument type {{n: number}} {whole}"),
            "Property type 'a' is not assignable to type number",
        ],
    );
}

#[test]
fn library_sources_are_checked() {
    let f = Fixture::master(ONOFF);
    let own = super::file("/lib/master.js", &format!("{ONOFF}\nonoff('X')"));
    assert_eq!(checks::diagnostics(f.world(&own)).len(), 1);
}

#[test]
fn texts_for_flattened_parameters() {
    let request = "is not assignable to parameter type Schema.Request | Schema.Request[]";
    let mixed = "is not assignable to parameter type string | Schema.Request | (string | Schema.Request)[]";
    let cases = [
        ("addRequests({ addRange: 1 })", format!("Argument type {{addRange: number}} {request}")),
        ("addRequests([1, 'a'])", format!("Argument type (number | string)[] {request}")),
        ("addRequests('a')", format!("Argument type 'a' {request}")),
        ("addRequests([...[1]])", format!("Argument type number[] {request}")),
        ("mixed({ bad: 1 })", format!("Argument type {{bad: number}} {mixed}")),
        ("mixed(1)", format!("Argument type number {mixed}")),
        (
            "empty(1)",
            "Argument type number is not assignable to parameter type Schema.Empty | Schema.Empty[]".to_owned(),
        ),
        (
            "addSheetRequests({ bad: 1 })",
            "Unknown key 'bad' in an object for parameter type GoogleAppsScript.Sheets.Schema.Request".to_owned(),
        ),
    ];
    for (call, message) in cases {
        assert_eq!(problems(call), [message], "{call}");
    }
    for call in ["addRequests({ addRange: {}, ['a' + 1]: 1 })", "addRequests(null)", "addRequests(x ? 1 : { addRange: {} })", "addRequests([])"] {
        assert_eq!(problems(call), Vec::<String>::new(), "{call}");
    }
}

#[test]
fn flattened_types_written_in_place() {
    let items = "parameter type {id: number, name?: string} | {id: number, name?: string}[]";
    let strings = "parameter type string | string[]";
    let enums = "parameter type 'On' | 'Off' | ('On' | 'Off')[]";
    check_onoff(
        "/** @param {{id: number, name?: string}} items */
function f(...items) { return items.flat() }
f({ id: 1 }, [[{ name: 'a' }]], [[[{ name: 'a' }]]], { id: 1, [[bad]]: 2 })
/** @param {string} items */
function g(...items) { return items.flat() }
g('a', ['b'], [[1]], [[[1]]], [[null]], [[{ a: 1 }]], x ? 1 : 'a', ['a', 1])
/** @param {On|Off} items */
function h(...items) { return items.flat() }
h('On', ['On'], [['X']], [[['X']]], [[null]])",
        &[
            &format!("Argument type {{name: string}} is not assignable to {items}"),
            &format!("Argument type [{{name: string}}] is not assignable to {items}"),
            "Unknown key 'bad' in an object for parameter type {id: number, name?: string}",
            &format!("Argument type number is not assignable to {strings}"),
            &format!("Argument type number[] is not assignable to {strings}"),
            &format!("Argument type null is not assignable to {strings}"),
            &format!("Argument type {{a: number}} is not assignable to {strings}"),
            &format!("Argument type 'X' is not assignable to {enums}"),
            &format!("Argument type string[] is not assignable to {enums}"),
            &format!("Argument type null is not assignable to {enums}"),
        ],
    );
}

#[test]
fn an_array_for_a_parameter_that_is_not_flattened_is_left_to_the_language_server() {
    assert_eq!(problems("addEach(prots.map(prot => ({ addRange: {} })))"), Vec::<String>::new());
}

#[test]
fn defaults_without_a_required_key() {
    let whole = "is not assignable to variable type {mode: ('On' | 'Off' | null)}";
    check_onoff(
        "/** @param {{mode: On|Off|null}} o */
function a(o = [[{}]]) {}
/** @param {{mode: On|Off|null}} o */
function b({ mode = null } = {}) {}",
        &[&format!("Initializer type {{}} {whole}")],
    );
}

#[test]
fn lowercase_types_are_no_constants() {
    check_onoff(
        "const object = 'OBJECT', array = 'ARRAY'
/** @param {{wrap: object|array|null}} o */
function a(o = {}) {}
a({wrap: 'X'})
a({wrap: {}})
/** @param {array|Date} p */
function b(p) {}
b([])
b(new Date())
/** @param {object|On} p */
function c(p) {}
c({})
c('X')",
        &[],
    );
}

#[test]
fn a_class_fits_itself_in_another_copy_of_its_file() {
    let source = "const Kind = 'KIND'
class Values {}
/** @return {Values} */
function make() { return new Values() }
/** @param {Kind|Values} v */
function take(v) {}
";
    let f = Fixture::master(source);
    let own = super::file("/lib/master.js", &format!("{source}take(MASTER.make())"));
    assert_eq!(checks::diagnostics(f.world(&own)), []);
}

const CHAINS: &str = "class Base {
  /** @return {this} */
  again() { return this }
  plain() { return this }
}
class Requests extends Base {
  /**
   * @param {Schema.Request} items
   * @return {this}
   */
  add(...items) { this.items = items.flat(); return this }
}
class Holder {
  /** @type {Requests} */
  written
  made = new Requests()
  changed = new Requests()
  constructor() {
    /** @type {Requests} */
    this.documented = null
    this.assigned = new Requests()
    this.twice = new Requests()
    this.twice = null
    this.changed = null
  }
  run() { this.assigned.add({ bad: 1 }) }
}
class Sub extends Holder {}";

#[test]
fn unknown_keys_after_chains_and_on_fields() {
    let f = Fixture::master(CHAINS).with_types(SCHEMA);
    let count = |call: &str| {
        let text = format!("const {{ Requests, Holder, Sub }} = MASTER\nconst holder = new Holder()\n{call}");
        f.check(&text, |w| checks::diagnostics(w).len())
    };
    for object in [
        "new Requests()",
        "new Requests().add()",
        "new Requests().again()",
        "new Requests().plain()",
        "new Requests().again().plain().add({ addRange: {} })",
        "holder.written",
        "holder.made",
        "holder.documented",
        "holder.assigned",
        "holder.written.again()",
        "new Sub().assigned",
    ] {
        assert_eq!(count(&format!("{object}.add({{ bad: 1 }})")), 1, "{object}");
        assert_eq!(count(&format!("{object}.add({{ addRange: {{}} }})")), 0, "{object}");
    }
    // these may be something else by then
    for object in ["holder.twice", "holder.changed", "holder.missing"] {
        assert_eq!(count(&format!("{object}.add({{ bad: 1 }})")), 0, "{object}");
    }
    let own = super::file("/lib/master.js", CHAINS);
    assert_eq!(checks::diagnostics(f.world(&own)).len(), 1);
}

const INTERFACES: &str = "declare namespace Api {
  interface Named { name?: string }
  interface Sized extends Named { size?: number }
  interface Deep extends Sized, Marked<string> { deep?: Sized }
  interface Marked<T> { mark?: T; marks?: T[] }
  interface Page<Item, Extra = {}> { items?: Item[]; first?: Item }
  interface Merged { one?: number }
  interface Merged { two?: number }
  interface Open extends Named { [key: string]: any }
  interface FromOpen extends Open { size?: number }
  interface FromUnknown extends Missing { size?: number }
  interface FromBuiltIn extends Omit<Named, 'name'> { size?: number }
  interface List extends Array<string> { size?: number }
  interface Loop extends Loop { size?: number }
  type Alias = { alias?: number }
  interface FromAlias extends Alias { size?: number }
}
declare namespace Other { interface Local extends Api.Named { near?: Near } interface Near { x?: number } }";

#[test]
fn unknown_keys_of_extended_and_generic_interfaces() {
    let f = Fixture::master("").with_types(INTERFACES);
    let problems = |ty: &str, object: &str| {
        let text = format!("/** @param {{{ty}}} items */\nfunction f(...items) {{ return items.flat() }}\nf({object})");
        f.check(&text, |w| checks::diagnostics(w).into_iter().map(|d| d.message).collect::<Vec<_>>())
    };
    for (ty, good, bad) in [
        ("Api.Sized", "{ name: 'a', size: 1 }", "{ name: 'a', bad: 1 }"),
        ("Api.Deep", "{ name: 'a', mark: 'a', deep: { name: 'b' } }", "{ deep: { name: 'a', bad: 1 } }"),
        ("Api.Page<Api.Named>", "{ items: [{ name: 'a' }], first: {} }", "{ items: [{ bad: 1 }] }"),
        ("Api.Page<Api.Named>", "{ first: { name: 'a' } }", "{ first: { bad: 1 } }"),
        ("Api.Page", "{ first: { any: 1 } }", "{ bad: 1 }"),
        ("Api.Merged", "{ one: 1, two: 2 }", "{ one: 1, bad: 2 }"),
        ("Api.FromAlias", "{ alias: 1, size: 2 }", "{ bad: 1 }"),
        ("Other.Local", "{ name: 'a', near: { x: 1 } }", "{ near: { bad: 1 } }"),
    ] {
        assert_eq!(problems(ty, good), Vec::<String>::new(), "{ty}");
        assert_eq!(problems(ty, bad), [format!("Unknown key 'bad' in an object for parameter type {ty}")], "{ty}");
    }
    assert_eq!(problems("Api.Marked<string>", "{ mark: 1 }").len(), 1);
    for ty in ["Api.Open", "Api.FromOpen", "Api.FromUnknown", "Api.FromBuiltIn", "Api.List", "Api.Loop"] {
        assert_eq!(problems(ty, "{ other: 1 }"), Vec::<String>::new(), "{ty}");
    }
}

#[test]
fn interfaces_merge_across_files() {
    let f = Fixture::master("").with_types("interface Box { a?: number }").with_types("interface Box { b?: number }");
    let check = |object: &str| {
        let text = format!("/** @param {{Box}} o */\nfunction f(...o) {{ return o.flat() }}\nf({object})");
        f.check(&text, |w| checks::diagnostics(w).len())
    };
    assert_eq!((check("{ a: 1, b: 2 }"), check("{ c: 1 }")), (0, 1));
}

#[test]
fn a_part_of_a_union_that_is_not_understood_hides_nothing_else() {
    let f = Fixture::master("");
    let doc = |ty: &str| format!("/** @param {{{ty}}} o */\nfunction f(...o) {{ return o.flat() }}\n");
    // still no report, but `named` below isn't silent either
    assert_eq!(f.check(&(doc("{a?: number}|(A & B)") + "f({ b: 1 })"), |w| checks::diagnostics(w).len()), 0);
    let callback = "/** @callback Done\n * @param {string} a */\n/** @param {Done|On} o */\nfunction f(o) {}\nf('X')";
    assert_eq!(f.check(callback, |w| checks::diagnostics(w).len()), 0);
}
