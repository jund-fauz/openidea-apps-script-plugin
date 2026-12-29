// Runs the type checker as the plugin does, on the cases of the JetBrains plugin's AppsScriptTypeCheckTest.
// Usage: node tests/checker.cjs [<typescript.js>]   (without it: the one of the installed OpenIDEA)
const fs = require('fs'), os = require('os'), path = require('path')
const {spawn} = require('child_process')
const assets = path.join(__dirname, '..', 'assets')
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'checker-')).replace(/\\/g, '/')
const put = (name, text) => { fs.writeFileSync(`${dir}/${name}`, text); return `${dir}/${name}` }
const types = put('types.d.ts', `declare namespace GoogleAppsScript {
  interface Sheet { getName(): string }
  interface Move { dimension?: "ROWS" | "COLUMNS"; count?: number }
  interface AdminDirectory { Users: { list(): string } }
  interface AdminReports { Activities: { list(user: string, application: string): string } }
  interface Drive { Files: { create(file: object): string } }
}
declare var AdminDirectory: GoogleAppsScript.AdminDirectory | undefined;
declare var Drive: GoogleAppsScript.Drive | undefined;
declare const Mover: { move(request: { move: GoogleAppsScript.Move }): void }
declare const SpreadsheetApp: { getActiveSheet(): GoogleAppsScript.Sheet }
declare const Sheets: { read(): string } | undefined
declare const Over: { open(name: string): void; open(name: string, at: number): void; open(at: number, name: string): void }`)
const master = put('master.js', `var MergeAll = 'MERGE_ALL', MergeRows = 'MERGE_ROWS'
const hidden = 1
/**
 * @typedef {{unique?: boolean}} ListOptions
 * @template T
 */
class MList extends Array {}
class MText { upper() { return 'A' } }
/** @return {MText} */
function initText() { return new MText() }
/** @param {{rows?: number}} items */
function add(...items) { items = items.flat(); return items.length }
/** @param {string} names */
function join(...names) { return names.join() }
/** @param {MergeAll|MergeRows} type */
function merge(type) { return type }
function loose(a, b) { return a }
/** @param {Object} event */
function detail(event) { return event }
Array.prototype.last = function () { return this[this.length - 1] }
/** @template T */
class MObject {
  /** @param {Object<string, T>} object */
  constructor(object) { this.forEach((key, value) => { if (!(key in this)) this[key] = value }) }
  /** @param {function(string, T): void} callback */
  forEach(callback) {}
  /** @return {string[]} */
  keys() { return [] }
}
/**
 * @param {Object} object
 * @return {MObject}
 */
function initObject(object = {}) { return new MObject(object) }`)
const bundled = put('bundled.js', `;(function (root) {
  if (typeof module !== 'undefined' && module.exports) module.exports = root
  else if (typeof exports !== 'undefined') exports.root = root
})(this)
/** @return {MText} */
function initBundled() { return initText() }`)
const child = spawn(process.execPath, [`${assets}/start-checker.cjs`, `${assets}/checker.cjs`, ...process.argv.slice(2)])
child.stderr.pipe(process.stderr)
const waiting = new Map()
require('readline').createInterface({input: child.stdout}).on('line', line => {
  const answer = JSON.parse(line)
  if (answer.fatal) { console.log('FAIL', answer.fatal); process.exit(1) }
  waiting.get(answer.id)(answer)
})
let id = 0, failed = 0
async function check(name, code, wanted, {strict = false, other, services = [], retyped = {}} = {}) {
  const file = `${dir}/Code${++id}.js`, overlays = {[file]: code}
  if (other) overlays[`${dir}/Other.js`] = other
  const request = {id, file, project: Object.keys(overlays), types: [types, `${assets}/es2025.d.ts`], libraries: [{name: 'MASTER', files: [master, bundled]}], services, retyped, strict, overlays}
  const answer = await new Promise(done => { waiting.set(id, done); child.stdin.write(JSON.stringify(request) + '\n') })
  const found = answer.error ?? answer.diagnostics.map(d => `${d.warning ? 'warning ' : ''}TS${d.code}:${code.slice(d.start, d.end)}`)
  const ok = JSON.stringify(found) === JSON.stringify(wanted)
  if (!ok) failed++
  console.log(ok ? 'ok  ' : 'FAIL', name, ok ? '' : JSON.stringify(found))
}
(async () => {
  await check('type errors', "/** @type {number} */\nlet count = 1\ncount = 'one'\nSpreadsheetApp.getActiveSheet().getNam()\nmissing()",
    ['TS2322:count', 'TS2551:getNam', 'TS2304:missing'])
  const reports = "AdminDirectory.Activities.list('all', 'drive')\nAdminDirectory.Nope"
  await check('a service has the types of its version', reports, ['TS2339:Nope'],
    {services: ['AdminDirectory'], retyped: {AdminDirectory: 'GoogleAppsScript.AdminReports'}})
  await check('a version without types is not checked', "Drive.Files.insert({ title: 'a' })", [], {services: ['Drive'], retyped: {Drive: 'any'}})
  await check('the default version is back', "Drive.Files.insert({ title: 'a' })", ['TS2339:insert'], {services: ['Drive']})
  await check('a value of Google in a variable', "const move = { dimension: 'ROWS' }\nMover.move({ move })\nlet dimension = 'ROWS'\nMover.move({ move: { dimension } })", [])
  await check('a wrong value of Google', "Mover.move({ move: { dimension: 'ROWZ' } })\nconst move = { dimension: 'ROWS', count: 'a' }\nMover.move({ move: { count: 'a' } })", ['TS2322:dimension', 'TS2322:count'])
  await check('a string for an enum of the project', "/** @param {'A'|'B'} name */\nfunction own(name) {}\nlet name = 'A'.trim()\nown(name)", ['TS2345:name'])
  await check('library types', "/** @type {MText} */\nconst text = MASTER.initText()\ntext.upper()\ntext.lower()\nMASTER.hidden\nMASTER.join(1, 'a')\n/** @type {MList<string>} */\nlet list\n[1].last()\nMASTER.loose()\nMASTER.detail({}).range",
    ['TS2339:lower', 'TS2339:hidden', 'TS2345:1'])
  await check('members only known at run time', "const Keys = MASTER.initObject({ A: 'a', B: 'b' }), { A, B } = Keys\nKeys.A.length\nKeys.keys().nope\nclass Own { fill(key) { this[key] = 1 } }\nnew Own().any\nmissing()",
    ['TS2339:nope', 'TS2304:missing'])
  await check('members of other classes', "class Fixed { fill(key) { this['a'] = 1; function f() { this[key] = 1 }; ({ g() { this[key] = 1 } }) } static make(key) { this[key] = 1 } }\nnew Fixed().other\nclass Items extends Array { put(i) { this[i] = 1 } }\nnew Items().other",
    ['TS2339:other', 'TS2339:other'])
  await check('a package bundled for Node.js in a library', 'MASTER.initBundled().upper()\nMASTER.initBundled().lower()', ['TS2339:lower'])
  await check('import of a library global', 'const { initText, merge } = MASTER\ninitText().upper()', [])
  await check('flattened rest', "MASTER.add()\nMASTER.add({ rows: 1 }, [{ rows: 2 }])\nMASTER.add({ rows: 'x' })", ['TS2322:rows'])
  await check('string enums', "MASTER.merge(MASTER.MergeAll)\nMASTER.merge('MERGE_ROWS')\nMASTER.merge('OTHER')\nlet type = MASTER.MergeAll\ntype = MASTER.MergeRows\n/** @param {Left|Right} side */\nfunction move(side) {}\nmove('Left')\nmove('Down')",
    ["TS2345:'OTHER'", "TS2345:'Down'"])
  await check('one scope', "resize('big')\nconst twice = 2", ["TS2345:'big'", 'TS2451:twice'],
    {other: '/** @param {number} size */\nfunction resize(size) {}\nconst twice = 1'})
  const classes = `class Named { toString() { return 'a' } }
class Child extends Named {}
class Plain { fill(key) { this[key] = 1 } }
class Items extends Array {}
/** @param {string} a @param {string} [b] @param {number} [c] */
function f(a, b, c) {}
/** @param {'x'|'y'} a */
function literal(a) {}
/** @param {number} a */
function number(a) {}
/** @param {string|number} a */
function either(a) {}
/** @param {string} names */
function rest(...names) {}
class Made {
  /** @param {string} a */
  constructor(a) {}
}
`
  await check('objects as strings', classes + "f(new Named())\nf(new Child(), (new Named()))\nf(new Date())\nf(new Items())\neither(new Named())\nrest('a', new Named())\nnew Made(new Named())\n'a'.concat(new Named())", [])
  await check('objects without toString', classes + "f(new Plain())\neither(new Plain())\nrest('a', new Plain())\nnew Made(new Plain())\nf([new Made(new Plain())][0])\nconst mixed = Math.random() ? new Named() : new Plain()\nf(mixed)",
    ['warning TS2345:new Plain()', 'warning TS2345:new Plain()', 'warning TS2345:new Plain()', 'warning TS2345:new Plain()',
      'warning TS2345:[new Made(new Plain())][0]', 'warning TS2345:new Plain()', 'warning TS2345:mixed'])
  await check('other arguments of the call', classes + "f(new Named(), new Plain(), 'c')\nf(new Named(), 1)\nmissing()",
    ['warning TS2345:new Plain()', "TS2345:'c'", 'TS2345:1', 'TS2304:missing'])
  await check('not an object of a class', classes + "f(1)\nf({ a: 1 })\nf(['a'])\nf(() => 'a')\nf(Named)\nliteral(new Named())\nnumber(new Named())\n// @ts-ignore\nf(new Plain())",
    ['TS2345:1', 'TS2345:{ a: 1 }', "TS2345:['a']", "TS2345:() => 'a'", 'TS2345:Named', 'TS2345:new Named()', 'TS2345:new Named()'])
  await check('overloads', classes + "Over.open(new Named())\nOver.open(new Plain(), 1)\nOver.open(new Named(), 'x')\nOver.open(true)",
    ['warning TS2769:new Plain()', 'TS2769:open', 'TS2345:true'])
  await check('numbers for string methods', classes + "'a'.replaceAll('a', 5)\n'a'.replaceAll(1, 2)\n'a'.replace(/a/, 5)\n'a'.includes(1)\n'a'.concat('b', 1)\n'a'.padStart(5, 0)\n/** @type {number|string} */\nconst id = JSON.parse('1')\n'a'.startsWith(id)\n'a'.replaceAll('a', new Named())\n'a'.replaceAll('a', new Plain())\n'a'.replaceAll('a', true)\n'a'.at('1')",
    ['warning TS2769:5', 'warning TS2769:1', 'warning TS2769:2', 'warning TS2769:5', 'warning TS2345:1', 'warning TS2345:1', 'warning TS2345:0',
      'warning TS2345:id', 'warning TS2769:new Plain()', 'TS2769:true', "TS2345:'1'"])
  await check('numbers for other methods', "class Text { includes(/** @type {string} */ a) {} }\nnew Text().includes(1)\nconst { log } = { log: (/** @type {string} */ a) => a }\nlog(1)",
    ['TS2345:1', 'TS2345:1'])
  await check('library class as string', "MASTER.join(MASTER.initText(), MASTER.initObject({}))",
    ['warning TS2345:MASTER.initText()', 'warning TS2345:MASTER.initObject({})'])
  await check('strict objects as strings', classes + "f(new Named())\nf(/** @type {Named|undefined} */ (JSON.parse('1')))",
    ['TS7006:key', "TS2345:(JSON.parse('1'))"], {strict: true})
  await check('strict', 'function f(a) { return a }\nSheets.read()', ['TS7006:a', 'TS18048:Sheets'], {strict: true})
  await check('offsets after rewritten code', "/** @param {string} a */\nfunction f(...a) {}\nvar x = 1, y = 2\nf('a', true)\nmissing()", ['TS2345:true', 'TS2304:missing'])
  await check('functions of ES2025', "new Set([1]).union(new Set(['a'])).size.nope\nIterator.from([1]).take(1).toArray().nope\nRegExp.escape(1)\n;[2, 1].toSorted().nope\nnew Intl.DurationFormat('en').nope",
    ['TS2339:nope', 'TS2339:nope', 'TS2345:1', 'TS2339:nope', 'TS2339:nope'])
  await check('ignore comment', '// @ts-ignore\nmissing()', [])
  child.stdin.end()
  fs.rmSync(dir, {recursive: true})
  process.exitCode = failed ? 1 : 0
})()
