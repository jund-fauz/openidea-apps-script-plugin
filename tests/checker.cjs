// Runs the type checker as the plugin does, on the cases of the JetBrains plugin's AppsScriptTypeCheckTest.
// Usage: node tests/checker.cjs [<typescript.js>]   (without it: the one of the installed OpenIDEA)
const fs = require('fs'), os = require('os'), path = require('path')
const {spawn} = require('child_process')
const assets = path.join(__dirname, '..', 'assets')
const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'checker-')).replace(/\\/g, '/')
const put = (name, text) => { fs.writeFileSync(`${dir}/${name}`, text); return `${dir}/${name}` }
const types = put('types.d.ts', `declare namespace GoogleAppsScript { interface Sheet { getName(): string } }
declare const SpreadsheetApp: { getActiveSheet(): GoogleAppsScript.Sheet }
declare const Sheets: { read(): string } | undefined`)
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
const child = spawn(process.execPath, [`${assets}/start-checker.cjs`, `${assets}/checker.cjs`, ...process.argv.slice(2)])
child.stderr.pipe(process.stderr)
const waiting = new Map()
require('readline').createInterface({input: child.stdout}).on('line', line => {
  const answer = JSON.parse(line)
  if (answer.fatal) { console.log('FAIL', answer.fatal); process.exit(1) }
  waiting.get(answer.id)(answer)
})
let id = 0, failed = 0
async function check(name, code, wanted, {strict = false, other} = {}) {
  const file = `${dir}/Code${++id}.js`, overlays = {[file]: code}
  if (other) overlays[`${dir}/Other.js`] = other
  const request = {id, file, project: Object.keys(overlays), types: [types], libraries: [{name: 'MASTER', files: [master]}], services: [], strict, overlays}
  const answer = await new Promise(done => { waiting.set(id, done); child.stdin.write(JSON.stringify(request) + '\n') })
  const found = answer.error ?? answer.diagnostics.map(d => `TS${d.code}:${code.slice(d.start, d.end)}`)
  const ok = JSON.stringify(found) === JSON.stringify(wanted)
  if (!ok) failed++
  console.log(ok ? 'ok  ' : 'FAIL', name, ok ? '' : JSON.stringify(found))
}
(async () => {
  await check('type errors', "/** @type {number} */\nlet count = 1\ncount = 'one'\nSpreadsheetApp.getActiveSheet().getNam()\nmissing()",
    ['TS2322:count', 'TS2551:getNam', 'TS2304:missing'])
  await check('library types', "/** @type {MText} */\nconst text = MASTER.initText()\ntext.upper()\ntext.lower()\nMASTER.hidden\nMASTER.join(1, 'a')\n/** @type {MList<string>} */\nlet list\n[1].last()\nMASTER.loose()\nMASTER.detail({}).range",
    ['TS2339:lower', 'TS2339:hidden', 'TS2345:1'])
  await check('members only known at run time', "const Keys = MASTER.initObject({ A: 'a', B: 'b' }), { A, B } = Keys\nKeys.A.length\nKeys.keys().nope\nclass Own { fill(key) { this[key] = 1 } }\nnew Own().any\nmissing()",
    ['TS2339:nope', 'TS2304:missing'])
  await check('members of other classes', "class Fixed { fill(key) { this['a'] = 1; function f() { this[key] = 1 }; ({ g() { this[key] = 1 } }) } static make(key) { this[key] = 1 } }\nnew Fixed().other\nclass Items extends Array { put(i) { this[i] = 1 } }\nnew Items().other",
    ['TS2339:other', 'TS2339:other'])
  await check('import of a library global', 'const { initText, merge } = MASTER\ninitText().upper()', [])
  await check('flattened rest', "MASTER.add()\nMASTER.add({ rows: 1 }, [{ rows: 2 }])\nMASTER.add({ rows: 'x' })", ['TS2322:rows'])
  await check('string enums', "MASTER.merge(MASTER.MergeAll)\nMASTER.merge('MERGE_ROWS')\nMASTER.merge('OTHER')\nlet type = MASTER.MergeAll\ntype = MASTER.MergeRows\n/** @param {Left|Right} side */\nfunction move(side) {}\nmove('Left')\nmove('Down')",
    ["TS2345:'OTHER'", "TS2345:'Down'"])
  await check('one scope', "resize('big')\nconst twice = 2", ["TS2345:'big'", 'TS2451:twice'],
    {other: '/** @param {number} size */\nfunction resize(size) {}\nconst twice = 1'})
  await check('strict', 'function f(a) { return a }\nSheets.read()', ['TS7006:a', 'TS18048:Sheets'], {strict: true})
  await check('offsets after rewritten code', "/** @param {string} a */\nfunction f(...a) {}\nvar x = 1, y = 2\nf('a', true)\nmissing()", ['TS2345:true', 'TS2304:missing'])
  await check('ignore comment', '// @ts-ignore\nmissing()', [])
  child.stdin.end()
  fs.rmSync(dir, {recursive: true})
  process.exitCode = failed ? 1 : 0
})()
