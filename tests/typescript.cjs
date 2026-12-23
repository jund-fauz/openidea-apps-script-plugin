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
      moduleDetection: ts.ModuleDetectionKind.Legacy, lib: ['lib.es2020.d.ts'],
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
  check('problems of ' + path.basename(file),
    found.map(d => d.code + ' ' + ts.flattenDiagnosticMessageText(d.messageText, ' ').slice(0, 200)), [])
}
const kode = config.fileNames.find(f => f.endsWith('/Kode.js'))
const text = ts.sys.readFile(kode)
const type = name => {
  const info = service.getQuickInfoAtPosition(kode, text.indexOf(name))
  return ts.displayPartsToString(info?.displayParts).replace(/^(const|function|\(parameter\)) /, '')
}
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
process.exit(failed ? 1 : 0)
