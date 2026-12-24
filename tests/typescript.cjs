const path = require('path')
const [tsFolder, out] = process.argv.slice(2).map(p => path.resolve(p))
const ts = require(path.join(tsFolder, 'lib/typescript.js'))
const libraries = JSON.parse(ts.sys.readFile(path.join(out, 'p1.base.json'))).files
const sources = ts.sys.readDirectory(out, ['.js'], ['node_modules']).filter(f => !libraries.includes(f))
// What OpenIDEA registers for a project without a configuration, and a project's own that extends the plugin's.
const own = process.env.TYPINGS_EXTENDS
if (own) ts.sys.writeFile(path.join(out, 'jsconfig.json'), JSON.stringify({ extends: './p1.base.json', include: ['*.js'] }))
const config = own
  ? ts.getParsedCommandLineOfConfigFile(path.join(out, 'jsconfig.json'), {}, {
    ...ts.sys,
    onUnRecoverableConfigFileDiagnostic: d => { throw new Error(ts.flattenDiagnosticMessageText(d.messageText, ' ')) },
  })
  : {
    errors: [],
    fileNames: [...sources, ...libraries],
    options: {
      allowJs: true, target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext,
      moduleResolution: ts.ModuleResolutionKind.Node10, allowNonTsExtensions: true, jsx: ts.JsxEmit.Preserve,
      allowSyntheticDefaultImports: true, strictNullChecks: true, strictFunctionTypes: true,
      moduleDetection: ts.ModuleDetectionKind.Legacy, lib: [2020, 2021, 2022, 2023, 2024].map(year => `lib.es${year}.d.ts`),
    },
  }
const service = ts.createLanguageService({
  ...ts.sys,
  getScriptFileNames: () => config.fileNames,
  getScriptVersion: () => '1',
  getScriptSnapshot: f => ts.sys.fileExists(f) ? ts.ScriptSnapshot.fromString(ts.sys.readFile(f)) : undefined,
  getCurrentDirectory: () => out,
  getCompilationSettings: () => config.options,
  getDefaultLibFileName: o => ts.getDefaultLibFilePath(o),
})
let failed = 0
const check = (name, actual, wanted) => {
  const ok = typeof wanted === 'function' ? wanted(actual) : JSON.stringify(actual) === JSON.stringify(wanted)
  if (!ok) failed++
  console.log(ok ? 'ok  ' : 'FAIL', name, ok ? '' : JSON.stringify(actual))
}
check('config', config.errors.map(e => ts.flattenDiagnosticMessageText(e.messageText, ' ')), [])
for (const file of config.fileNames.filter(f => !f.includes('node_modules'))) {
  const found = [...service.getSyntacticDiagnostics(file), ...service.getSemanticDiagnostics(file)]
  // the library's own code is only read for its types
  if (/\.KIT\.js$/.test(file)) continue
  check('problems of ' + path.basename(file),
    found.map(d => d.code + ' ' + ts.flattenDiagnosticMessageText(d.messageText, ' ').slice(0, 200)), [])
}
let kode, text
const open = name => {
  kode = config.fileNames.find(f => f.endsWith('/' + name))
  text = ts.sys.readFile(kode)
}
open('Kode.js')
const type = name => {
  const info = service.getQuickInfoAtPosition(kode, text.indexOf(name))
  return ts.displayPartsToString(info?.displayParts).replace(/^(const|function|\(parameter\)) /, '')
}
open('Modern.js')
for (const [name, wanted] of [['sortedNames', 'string[]'], ['joinedSets', 'Set<number>'], ['firstTwo', 'number[]'], ['escaped', 'string'],
  ['tried', 'Promise<number>'], ['halves', /^Float16Array/], ['replaced', 'string'], ['lasting', 'string'], ['grouped', /Partial<Record<.*number\[\]>>/]]) {
  check('ES2025: ' + name, type(name).replace(/^[^:]*: /, ''), t => wanted.test ? wanted.test(t) : t === wanted)
}
open('Kode.js')
check('instance of a library class', type('storage ='), t => /: .*Storage$/.test(t))
check('method of a library class', type('text ='), own ? 'text: string' : 'text: string | null')
check('callback of a generic class', type('name =>'), 'name: string')
check('result of a generic method', type('lengths ='), t => /MLArray<number>$/.test(t))
check('chained flattened calls', type('request ='), t => /Manipulation$/.test(t))
check('Apps Script itself', type('sheet ='), 'sheet: GoogleAppsScript.Spreadsheet.Sheet')
if (process.env.TYPINGS_BUNDLED) {
  check('newer fields of advanced services', type('specs ='), t => t.includes('GoogleAppsScript.Sheets.Schema.FilterSpec[]'))
}
check('globals of other files', type('own ='), 'own: Date')
check('a library type in JSDoc', type('given)'), t => /: .*Storage$/.test(t))
const names = (before, offset) => {
  const list = service.getCompletionsAtPosition(kode, text.indexOf(before) + offset, {})
  return (list?.entries ?? []).filter(e => e.kind !== ts.ScriptElementKind.warning).map(e => e.name).sort()
}
check('enum values of a library', names("paste('')", 7), ['PASTE_FORMAT', 'PASTE_NORMAL'])
check('enum values of the project', names("merge('')", 7), ['MergeAll', 'MergeVertically'])
check('option keys', names('({  })', 3), ['batch', 'withLog'])
check('typedef keys', names('= {  }', 4), ['name', 'order'])
check('members', names('.get(', 1), n => n.includes('get'))

open('Kit.js')
check('additions to a prototype', names('.lastItem()', 1), n => n.includes('lastItem') && n.includes('declaredItem'))
check('typedef before the @template of a class', names('= {  }', 4), ['deleteNull', 'flatting', 'unique', 'withLog'])
const kitTypes = {
  'cell =': 'number', 'held =': 'number', 'altered =': 'Holder<string>', 'value =>': 'number', 'ownValue =': '"a"', 'last =': 'any', 'declared =': 'number',
  'small =': '"SMALL"', 'changed =': 'string',
  'sliced =': 'KList<number>', 'spliced =': 'KList<number>', 'joined =': 'KList<number>', 'reversed =': 'number',
  'filled =': 'KList<number>', 'copied =': 'KList<number>', 'filtered =': 'KList<number>', 'mapped =': 'KList<string>',
  'flatMapped =': 'KList<string>', 'flattened =': 'KTable<string, number>', 'made =': 'KList<number>', 'indexed =': 'number',
  'all) =>': 'KList<number>', 'each of': 'number', 'cutOf =': 'KList<number>',
  'kSliced =': 'KTable<number, string>', 'kMapped =': 'KTable<number, number>',
  'ownSliced =': 'OwnList<number>', 'ownMapped =': 'OwnList<string>',
}
for (const [name, wanted] of Object.entries(kitTypes)) {
  check(name.split(' ')[0], type(name).replace(/^[^:]*: /, '').replace(/\b(KIT|MASTER)\./g, ''), wanted)
}
check('item that is found', type('foundItem ='), own ? 'foundItem: number' : 'foundItem: number | undefined')
const program = service.getProgram(), checker = program.getTypeChecker(), source = program.getSourceFile(kode)
/** The type of a variable written out: its members, or its signature. */
const written = name => {
  const statement = source.statements.find(s => s.declarationList?.declarations[0].name.text === name)
  const found = checker.getNonNullableType(checker.getTypeAtLocation(statement.declarationList.declarations[0].name))
  const [signature] = found.getCallSignatures()
  if (signature) return checker.signatureToString(signature)
  if (checker.isTupleType(found)) return checker.typeToString(found, undefined, ts.TypeFormatFlags.InTypeAlias)
  return found.getProperties().map(p => p.name + (p.flags & ts.SymbolFlags.Optional ? '?' : ''))
}
check('required and optional properties', written('found'), ['name', 'count?'])
check('function typedef', written('matcher'), t => /^\(arg0: string, arg1\?: number.*\): boolean$/.test(t))
check('tuple typedef', written('pair'), t => /^\[number, string\?\]$|^\[number, \(string \| undefined\)\?\]$/.test(t))
check('callback', written('visit'), '(entry: Entry, how: "Narrow" | "Wide"): boolean')
const signature = call => {
  const found = service.getSignatureHelpItems(kode, text.indexOf(call) + call.length, {})
  return found?.items[0].parameters.map(p => ts.displayPartsToString(p.displayParts))
}
check('rest parameter', signature("KIT.join("), ['...names: string[]'])
check('rest parameter of arrays', signature("KIT.rows("), ['...rows: string[]'])
check('flattened rest parameter', signature("KIT.cells("), ['...cells: ((string) | (string)[] | (string)[][])[]'])
check('undocumented parameters', signature("KIT.partly("), t => t[1].startsWith('second?:'))
check('undocumented parameters of an arrow function', signature("KIT.partlyArrow("), t => t[1].startsWith('second?:'))
check('keys for an own function', names('drive({  }', 8), ['mode', 'size'])
check('enum in an object for an own function', names("mode: '", 7), ['Fast', 'Slow'])
check('enum of an own method', names("turn('", 6), ['Left', 'Right'])
check('enum of an own field', names("side = '", 8), ['Left', 'Right'])
// the plugin offers these itself: the files of the project aren't corrected
check('keys for a rest parameter of an own function', names('many({  }', 7), n => !n.includes('mode'))
check('enum for a rest parameter of an own function', names("speeds('", 8), [])
check('keys for a rest parameter of arrays', names('lists({  }', 8), ['mode'])
check('keys where one is', names('drive({ m: 1', 9), ['mode', 'size'])
open('Own.js')
check('enum of a field where it is declared', names("side = '", 8), ['Left', 'Right'])
check('enum of a default', names("turn(side = '", 13), ['Left', 'Right'])
process.exit(failed ? 1 : 0)
