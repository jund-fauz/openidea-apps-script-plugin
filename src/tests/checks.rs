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
    let message = "Argument type number[] is not assignable to parameter type Request | Request[]";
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
        assert_eq!(problems(call), ["Unknown key 'bad' in an object for parameter type Request"], "{call}");
    }
}
