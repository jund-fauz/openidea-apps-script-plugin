'use strict'
/*
 * Checks Apps Script files with the TypeScript compiler. Started by AppsScriptTypeCheckService as
 *   node checker.cjs <path of typescript.js>
 * It reads one JSON request per line from stdin and answers each with one JSON line on stdout:
 *   {id, file, project: [path], overlays: {path: text}, types: [path], libraries: [{name, files: [path]}], services, retyped: {name: type}, strict}
 *   {id, diagnostics: [{start, end, code, message, warning?: true}]} or {id, error}
 */
const fs = require('fs')
const path = require('path')
const ts = require(process.argv[2])

const DECLARATIONS = '/__apps_script_env__/'
const FLATTEN = new Set(['flat', 'lazyFlat'])
const PROTOTYPES = {
  Array: 'Array<T>', String: 'String', Number: 'Number', Boolean: 'Boolean', Object: 'Object', Date: 'Date',
  Function: 'Function', RegExp: 'RegExp', Map: 'Map<K, V>', Set: 'Set<T>'
}
const CANNOT_FIND_NAME = new Set([2304, 2552])
const ANY = '/** @type {any} */ (undefined)'
const VALUE_USED_AS_TYPE = 2749
const POSSIBLY_UNDEFINED = 18048
const WRONG_ARGUMENT = 2345
const NOT_ASSIGNABLE = 2322
const NO_OVERLOAD = 2769

const isJs = file => !/\.d\.ts$/.test(file)
/** TypeScript only reads JavaScript from files called .js. */
const toScript = file => file.endsWith('.gs') ? file + '.js' : file

const libFolder = path.dirname(process.argv[2])
/** Types of ES2025 that the plugin may send along: TypeScript has them itself from 6.0 on. */
const isKnownType = file => lib !== 'lib.es2025.d.ts' || path.basename(file) !== 'es2025.d.ts'
/** The Apps Script runtime has the API of ES2025, although its parser stops at the syntax of ES2020. */
const lib = ['es2025', 'es2024', 'es2023', 'es2022', 'es2021', 'es2020'].map(name => `lib.${name}.d.ts`)
  .find(name => fs.existsSync(path.join(libFolder, name)))

const baseOptions = {
  allowJs: true,
  checkJs: true,
  target: ts.ScriptTarget.ES2020,
  lib: [lib],
  types: [],
  skipLibCheck: true,
  moduleDetection: ts.ModuleDetectionKind.Legacy
}

// ---- Reading Apps Script code the way the plugin's users write it ----

const parse = (file, text) =>
  ts.createSourceFile(file, text, ts.ScriptTarget.Latest, true, isJs(file) ? ts.ScriptKind.JS : ts.ScriptKind.TS)

function walk(node, visit) {
  visit(node)
  ts.forEachChild(node, child => walk(child, visit))
}

function boundNames(name) {
  if (ts.isIdentifier(name)) return [name.text]
  return name.elements.flatMap(element => ts.isOmittedExpression(element) ? [] : boundNames(element.name))
}

/** The globals of a file: those a library shows to its users (`function` and `var`), and the others. */
function topLevel(source) {
  const shared = new Set(), hidden = new Set()
  for (const statement of source.statements) {
    if (ts.isFunctionDeclaration(statement) && statement.name) shared.add(statement.name.text)
    else if (ts.isClassDeclaration(statement) && statement.name) hidden.add(statement.name.text)
    else if (ts.isVariableStatement(statement)) {
      const target = statement.declarationList.flags & ts.NodeFlags.BlockScoped ? hidden : shared
      statement.declarationList.declarations.flatMap(it => boundNames(it.name)).forEach(it => target.add(it))
    }
  }
  return {shared, hidden}
}

/** Names written to anywhere after their declaration. */
function writtenNames(sources) {
  const written = new Set()
  const add = node => {
    if (ts.isIdentifier(node)) written.add(node.text)
    else if (ts.isObjectLiteralExpression(node) || ts.isArrayLiteralExpression(node)) {
      walk(node, it => { if (ts.isIdentifier(it)) written.add(it.text) })
    }
  }
  for (const source of sources) walk(source, node => {
    if (ts.isBinaryExpression(node) && node.operatorToken.kind >= ts.SyntaxKind.FirstAssignment &&
      node.operatorToken.kind <= ts.SyntaxKind.LastAssignment) add(node.left)
    else if (ts.isPrefixUnaryExpression(node) || ts.isPostfixUnaryExpression(node)) add(node.operand)
    else if ((ts.isForInStatement(node) || ts.isForOfStatement(node)) && !ts.isVariableDeclarationList(node.initializer)) {
      add(node.initializer)
    }
  })
  return written
}

function isFlattened(parameter) {
  if (!ts.isIdentifier(parameter.name) || !parameter.parent.body) return false
  const name = parameter.name.text
  let found = false
  const visit = node => {
    if (found) return
    if (node !== parameter.parent && ts.isFunctionLike(node) &&
      node.parameters.some(it => boundNames(it.name).includes(name))) return
    if (ts.isCallExpression(node)) {
      const callee = node.expression
      const flattened = ts.isPropertyAccessExpression(callee) && FLATTEN.has(callee.name.text) ? callee.expression
        : ts.isIdentifier(callee) && FLATTEN.has(callee.text) ? node.arguments[0] : undefined
      if (flattened && ts.isIdentifier(flattened) && flattened.text === name) { found = true; return }
    }
    ts.forEachChild(node, visit)
  }
  visit(parameter.parent.body)
  return found
}

/**
 * Whether objects of a class get members only known at run time: `this[key] = value`, as wrappers of plain objects do.
 * A class with a base is left out: in a list `this[index]` is an item.
 */
function hasUnknownMembers(node) {
  if (node.heritageClauses?.length) return false
  let found = false
  const visit = it => {
    // these have a `this` of their own
    if (found || ts.isClassLike(it) || ts.isFunctionLike(it) && !ts.isArrowFunction(it)) return
    if (ts.isBinaryExpression(it) && it.operatorToken.kind === ts.SyntaxKind.EqualsToken) {
      const target = it.left
      if (ts.isElementAccessExpression(target) && target.expression.kind === ts.SyntaxKind.ThisKeyword &&
        !ts.isStringLiteralLike(target.argumentExpression) && !ts.isNumericLiteral(target.argumentExpression)) {
        found = true
        return
      }
    }
    ts.forEachChild(it, visit)
  }
  for (const member of node.members) {
    if (!ts.getModifiers(member)?.some(it => it.kind === ts.SyntaxKind.StaticKeyword)) ts.forEachChild(member, visit)
  }
  return found
}

/** Whether TypeScript takes [node] for the `module` or `exports` of a CommonJS module. It doesn't in parentheses. */
function isCommonJs(node) {
  if (!ts.isIdentifier(node) || node.text !== 'module' && node.text !== 'exports') return false
  const parent = node.parent
  return (ts.isPropertyAccessExpression(parent) || ts.isElementAccessExpression(parent)) && parent.expression === node ||
    ts.isCallExpression(parent) && parent.arguments.includes(node)
}

/**
 * Changes to the text TypeScript reads, so it understands code as Apps Script developers and WebStorm do:
 * - `@param {T} items` of `...items` is the type of each argument, where TypeScript reads it as that of the whole array,
 *   and arrays of T fit as well when the function flattens them;
 * - `@template` of a class belongs to the class, also after a `@typedef` in the same comment;
 * - a class that writes `this[key]` has members of any name;
 * - a global `var` that is never changed is a constant, so `var MergeAll = 'MERGE_ALL'` keeps its value as its type;
 * - with [isLibrary], `module.exports` and `exports` don't make a script a module, whose names nobody else would see;
 * - with [isLibrary], parameters without a documented type stay optional in the library's declarations.
 */
function findEdits(source, constants, isLibrary) {
  const edits = []
  const insert = (pos, text) => edits.push({pos, end: pos, text})
  walk(source, node => {
    if (ts.isClassDeclaration(node) && !ts.getEffectiveTypeParameterDeclarations(node).length) {
      const comment = (node.jsDoc || []).at(-1)
      const text = comment ? source.text.slice(comment.pos, comment.end) : ''
      const template = text.indexOf('@template')
      if (template > 0 && /@(typedef|callback)\b/.test(text.slice(0, template))) insert(comment.pos + template, '*/ /** ')
    }
    if (isLibrary && isCommonJs(node)) { insert(node.getStart(source), '('); insert(node.end, ')') }
    if (ts.isClassDeclaration(node) && hasUnknownMembers(node)) insert(node.members.pos, ' [key: string]: any;')
    if (!ts.isParameter(node)) return
    if (node.dotDotDotToken) {
      const type = ts.getJSDocParameterTags(node)[0]?.typeExpression?.type
      if (!type || ts.isJSDocVariadicType(type) || type.kind === ts.SyntaxKind.AnyKeyword || ts.isJSDocAllType(type)) return
      const flattened = isFlattened(node)
      const isArray = ts.isArrayTypeNode(type) ||
        ts.isTypeReferenceNode(type) && ts.isIdentifier(type.typeName) && /^(Readonly)?Array$/.test(type.typeName.text)
      if (isArray && !flattened) return
      const start = type.getStart(source), text = source.text.slice(start, type.end)
      const item = ts.isArrayTypeNode(type) ? text.slice(0, type.elementType.end - start) : text
      if (/[\r\n]/.test(item)) return
      edits.push({pos: start, end: type.end, text: flattened ? `...((${item})|(${item})[]|(${item})[][])` : `...(${item})`})
    } else if (isLibrary && !node.initializer && !ts.getJSDocType(node) && !ts.getJSDocTypeTag(node.parent)) {
      const owner = node.parent
      const isDeclared = ts.isFunctionDeclaration(owner) || ts.isMethodDeclaration(owner) || ts.isConstructorDeclaration(owner) ||
        ts.isVariableDeclaration(owner.parent) && owner.parent.parent.parent.parent === source
      if (!isDeclared || !owner.body) return
      const bare = ts.isArrowFunction(owner) && owner.parameters.length === 1 && source.text[owner.getStart(source)] !== '('
      if (bare) { insert(node.getStart(source), '('); insert(node.end, ` = ${ANY})`) } else insert(node.end, ` = ${ANY}`)
    }
  })
  for (const statement of source.statements) {
    if (!ts.isVariableStatement(statement)) continue
    const list = statement.declarationList
    if (list.flags & ts.NodeFlags.BlockScoped) continue
    if (list.declarations.every(it => it.initializer && boundNames(it.name).every(name => constants.has(name)))) {
      const start = list.getStart(source)
      edits.push({pos: start, end: start + 3, text: 'const'})
    }
  }
  return edits.sort((a, b) => a.pos - b.pos || a.end - b.end)
}

function applyEdits(text, edits) {
  let result = '', last = 0
  for (const edit of edits) {
    if (edit.pos < last) continue
    result += text.slice(last, edit.pos) + edit.text
    last = edit.end
  }
  return result + text.slice(last)
}

/** The offset in the original text of [offset] in the edited one. */
function originalOffset(offset, edits) {
  let shift = 0, last = 0
  for (const edit of edits) {
    if (edit.pos < last) continue
    last = edit.end
    const start = edit.pos + shift
    if (offset < start) break
    if (offset < start + edit.text.length) return Math.min(edit.pos + offset - start, edit.end)
    shift += edit.text.length - (edit.end - edit.pos)
  }
  return offset - shift
}

/** Prepares a set of files that share one global scope. */
function readSources(files, isLibrary) {
  const parsed = files.filter(it => isJs(it.name)).map(it => parse(it.name, it.text))
  const declared = new Map()
  for (const source of parsed) {
    const {shared, hidden} = topLevel(source)
    for (const name of [...shared, ...hidden]) declared.set(name, (declared.get(name) || 0) + 1)
  }
  const written = writtenNames(parsed)
  const constants = new Set([...declared].filter(([name, count]) => count === 1 && !written.has(name)).map(([name]) => name))
  const texts = new Map(files.map(it => [it.name, it.text])), edits = new Map()
  for (const source of parsed) {
    const found = findEdits(source, constants, isLibrary)
    edits.set(source.fileName, found)
    texts.set(source.fileName, applyEdits(source.text, found))
  }
  return {parsed, texts, edits}
}

/** Declares what code adds to built-in prototypes, such as `Array.prototype.lazyFlat = ...`, unless [known] does. */
function prototypeDeclarations(parsed, known) {
  const result = new Set()
  for (const source of parsed) walk(source, node => {
    if (!ts.isBinaryExpression(node) || node.operatorToken.kind !== ts.SyntaxKind.EqualsToken) return
    const target = node.left
    if (!ts.isPropertyAccessExpression(target) || !ts.isPropertyAccessExpression(target.expression)) return
    const owner = target.expression
    if (owner.name.text !== 'prototype' || !ts.isIdentifier(owner.expression)) return
    const type = Object.hasOwn(PROTOTYPES, owner.expression.text) && PROTOTYPES[owner.expression.text]
    const name = target.name.text
    if (type && !known.some(text => new RegExp(`\\b${name.replace(/\$/g, '\\$')}\\b`).test(text))) {
      result.add(`interface ${type} { ${name}(...args: any[]): any }`)
    }
  })
  return [...result].join('\n')
}

/** The values of the string constants of [parsed]. */
function stringConstants(parsed) {
  const initializers = new Map()
  for (const source of parsed) for (const statement of source.statements) {
    if (!ts.isVariableStatement(statement)) continue
    for (const it of statement.declarationList.declarations) {
      if (ts.isIdentifier(it.name) && it.initializer) initializers.set(it.name.text, it.initializer)
    }
  }
  const evaluate = (node, depth) => {
    if (!node || depth > 5) return undefined
    if (ts.isStringLiteralLike(node)) return node.text
    if (ts.isIdentifier(node)) return evaluate(initializers.get(node.text), depth + 1)
    if (!ts.isTemplateExpression(node)) return undefined
    let text = node.head.text
    for (const span of node.templateSpans) {
      const value = evaluate(span.expression, depth + 1)
      if (value === undefined) return undefined
      text += value + span.literal.text
    }
    return text
  }
  return {get: name => evaluate(initializers.get(name), 0)}
}

/**
 * The names in JSDoc types of [source] that stand for strings: a string constant such as `{MergeAll}`, or a name inside a
 * union that nothing declares.
 */
function findStringEnums(source, diagnostics, valueOf) {
  const found = new Map()
  for (const diagnostic of diagnostics) {
    if (!CANNOT_FIND_NAME.has(diagnostic.code) && diagnostic.code !== VALUE_USED_AS_TYPE) continue
    const node = ts.getTokenAtPosition(source, diagnostic.start)
    if (!node || !ts.isIdentifier(node) || !ts.isTypeReferenceNode(node.parent) || !(node.flags & ts.NodeFlags.JSDoc)) continue
    const value = valueOf(node.text)
    let parent = node.parent.parent
    while (ts.isParenthesizedTypeNode(parent)) parent = parent.parent
    if (value !== undefined) found.set(node.text, value)
    else if (diagnostic.code !== VALUE_USED_AS_TYPE && ts.isUnionTypeNode(parent) && !/^[A-Z]\d?$/.test(node.text)) {
      found.set(node.text, node.text)
    }
  }
  return found
}

const enumDeclarations = enums => [...enums].map(([name, value]) => `type ${name} = ${JSON.stringify(value)}`).join('\n')

// ---- Files ----

const diskCache = new Map()
function readDisk(file) {
  let stat
  try { stat = fs.statSync(file) } catch { return undefined }
  const cached = diskCache.get(file)
  if (cached && cached.time === stat.mtimeMs && cached.size === stat.size) return cached.text
  const text = fs.readFileSync(file, 'utf8').replace(/^\uFEFF/, '')
  diskCache.set(file, {time: stat.mtimeMs, size: stat.size, text})
  return text
}

const registry = ts.createDocumentRegistry()

/** A set of files kept between requests, so that only what changed is checked again. */
class Workspace {
  constructor() {
    this.files = new Map()
    this.options = baseOptions
    this.service = ts.createLanguageService({
      getCompilationSettings: () => this.options,
      getScriptFileNames: () => [...this.files.keys()],
      getScriptVersion: file => String(this.files.get(file)?.version ?? 0),
      getScriptSnapshot: file => {
        const text = this.files.get(file)?.text ?? readDisk(file)
        return text === undefined ? undefined : ts.ScriptSnapshot.fromString(text)
      },
      getCurrentDirectory: () => '/',
      getDefaultLibFileName: () => path.join(libFolder, lib).replace(/\\/g, '/'),
      useCaseSensitiveFileNames: () => true,
      fileExists: file => this.files.has(file) || fs.existsSync(file),
      readFile: file => this.files.get(file)?.text ?? readDisk(file)
    }, registry)
  }

  update(texts, options) {
    this.options = options
    for (const file of this.files.keys()) if (!texts.has(file)) this.files.delete(file)
    for (const [file, text] of texts) {
      const known = this.files.get(file)
      if (!known) this.files.set(file, {text, version: ++Workspace.versions})
      else if (known.text !== text) { known.text = text; known.version = ++Workspace.versions }
    }
  }
}
Workspace.versions = 0

const readFiles = (files, overlays = {}) => files.map(file => ({
  path: file, name: toScript(file), text: Object.hasOwn(overlays, file) ? overlays[file] : readDisk(file)
})).filter(it => it.text !== undefined)

// ---- Libraries ----

/** Writes `const A: "x"` as `const A = "x"`, so that `let value = LIBRARY.A` is a string rather than only "x". */
function withLiteralConstants(text) {
  const source = parse('library.d.ts', text), edits = []
  for (const statement of source.statements) {
    if (!ts.isVariableStatement(statement) || !(statement.declarationList.flags & ts.NodeFlags.Const)) continue
    for (const it of statement.declarationList.declarations) {
      if (it.type && ts.isLiteralTypeNode(it.type) && ts.isStringLiteral(it.type.literal)) {
        edits.push({pos: it.name.end, end: it.type.end, text: ' = ' + it.type.getText(source)})
      }
    }
  }
  return applyEdits(text, edits)
}

const libraryCache = new Map()

/**
 * The declarations of a library as its users see it: a namespace with its `function` and `var` globals. Its classes and
 * typedefs are types only, also available by their bare name because that is how JSDoc refers to them.
 */
function declareLibrary(name, sources, typeFiles) {
  const key = JSON.stringify([name, sources.map(it => [it.path, it.text]), typeFiles.map(it => it.path)])
  const cached = libraryCache.get(name)
  if (cached?.key === key) return cached.value

  const {parsed, texts} = readSources(sources, true)
  const declarations = sources.filter(it => !isJs(it.name))
  const prototypes = prototypeDeclarations(parsed, declarations.map(it => it.text))
  const constants = stringConstants(parsed)
  for (const it of typeFiles) texts.set(it.name, it.text)
  texts.set(DECLARATIONS + 'prototypes.d.ts', prototypes)

  const workspace = new Workspace()
  const options = {...baseOptions, strict: true, noImplicitAny: false, declaration: true, emitDeclarationOnly: true, outDir: DECLARATIONS + 'out', rootDir: undefined}
  workspace.update(texts, options)
  const enums = new Map()
  let program = workspace.service.getProgram()
  for (const it of parsed) {
    const source = program.getSourceFile(it.fileName)
    findStringEnums(source, program.getSemanticDiagnostics(source), constants.get).forEach((value, key) => enums.set(key, value))
  }
  if (enums.size) {
    texts.set(DECLARATIONS + 'enums.d.ts', enumDeclarations(enums))
    workspace.update(texts, options)
    program = workspace.service.getProgram()
  }

  const shared = new Set(), body = []
  for (const it of parsed) {
    topLevel(it).shared.forEach(name => shared.add(name))
    const source = program.getSourceFile(it.fileName)
    program.emit(source, (_, text) => body.push(text), undefined, true, undefined, true)
  }
  const text = withLiteralConstants([...body, enumDeclarations(enums)].join('\n'))
  const emitted = parse('library.d.ts', text)
  const types = new Map()
  for (const statement of emitted.statements) {
    if ((ts.isClassDeclaration(statement) || ts.isInterfaceDeclaration(statement) || ts.isTypeAliasDeclaration(statement)) && statement.name) {
      types.set(statement.name.text, statement.typeParameters || [])
    }
  }
  const values = new Set()
  for (const statement of emitted.statements) {
    if (ts.isFunctionDeclaration(statement) && statement.name) values.add(statement.name.text)
    else if (ts.isVariableStatement(statement)) statement.declarationList.declarations.flatMap(it => boundNames(it.name)).forEach(it => values.add(it))
  }
  const members = [...shared].filter(it => values.has(it))
  const onlyTypes = [...types.keys()].filter(it => !members.includes(it))
  const namespace = `declare namespace ${name} {\n${text.replace(/^(\s*)(export )?declare /gm, '$1')}\n` +
    `export { ${members.join(', ')} }\n${onlyTypes.length ? `export type { ${onlyTypes.join(', ')} }` : ''}\n}`
  const aliases = new Map()
  for (const [type, parameters] of types) {
    if (enums.has(type)) continue
    const names = parameters.map(it => it.name.text)
    const list = parameters.map(it => it.name.text + ' = any')
    aliases.set(type, `type ${type}${names.length ? `<${list.join(', ')}>` : ''} = ${name}.${type}${names.length ? `<${names.join(', ')}>` : ''}`)
  }
  const value = {
    name, namespace, aliases, declarations, prototypes, enums, members: new Set([...members, ...onlyTypes])
  }
  libraryCache.set(name, {key, value})
  return value
}

// ---- Objects passed as strings ----

/** TypeScript only reports the first wrong argument of a call, so each further one takes another round. */
const MAX_ROUNDS = 10

/** The arguments an error is about: the one it is at, or all of a call that fits no overload. */
function wrongArguments(source, diagnostic) {
  const start = diagnostic.start, end = start + diagnostic.length
  for (let node = ts.getTokenAtPosition(source, start); node; node = node.parent) {
    if (!ts.isCallExpression(node) && !ts.isNewExpression(node) || !node.arguments) continue
    const inner = it => ts.isParenthesizedExpression(it) ? inner(it.expression) : it
    const exact = node.arguments.find(it => [it, inner(it)].some(at => at.getStart(source) === start && at.end === end))
    if (exact) return [exact]
    if (diagnostic.code === NO_OVERLOAD && start < node.expression.end && end <= node.arguments.end) return [...node.arguments]
  }
  return []
}

/** Whether an argument is for a method of JavaScript's own strings: these turn it into a string before using it. */
function isForStringMethod(program, argument) {
  const callee = argument.parent.expression
  if (!ts.isCallExpression(argument.parent) || !ts.isPropertyAccessExpression(callee)) return false
  return !!program.getTypeChecker().getSymbolAtLocation(callee.name)?.declarations?.some(it =>
    ts.isInterfaceDeclaration(it.parent) && it.parent.name.text === 'String' && program.isSourceFileDefaultLibrary(it.getSourceFile()))
}

/**
 * What to warn about when an argument that doesn't fit becomes a string at run time; empty when its class has a toString()
 * for that. Undefined when it stays an error: no string is wanted, or it is neither an object of a class nor a number for
 * a method that is known to turn it into a string.
 */
function stringCast(program, argument) {
  const checker = program.getTypeChecker()
  if (ts.isSpreadElement(argument)) return undefined
  const wanted = checker.getContextualType(argument)
  if (!wanted || !(wanted.isUnion() ? wanted.types : [wanted]).some(it => it.flags & ts.TypeFlags.String)) return undefined
  const given = checker.getTypeAtLocation(argument)
  const type = given.isTypeParameter() ? checker.getBaseConstraintOfType(given) ?? given : given
  const wrong = (type.isUnion() ? type.types : [type]).filter(it => !checker.isTypeAssignableTo(it, wanted))
  const isInstance = it => it.flags & ts.TypeFlags.Object && it.symbol?.flags & (ts.SymbolFlags.Class | ts.SymbolFlags.Interface) &&
    !it.getCallSignatures().length && !it.getConstructSignatures().length && !checker.isArrayType(it) && !checker.isTupleType(it)
  const numbers = wrong.filter(it => it.flags & ts.TypeFlags.NumberLike), objects = wrong.filter(isInstance)
  if (!wrong.length || numbers.length + objects.length < wrong.length) return undefined
  if (numbers.length && !isForStringMethod(program, argument)) return undefined
  const hasOwn = it => checker.getPropertyOfType(it, 'toString')?.declarations?.some(declaration =>
    !(ts.isInterfaceDeclaration(declaration.parent) && declaration.parent.name.text === 'Object'))
  const plain = objects.filter(it => !hasOwn(it)).map(it => checker.typeToString(it))
  const reasons = []
  if (numbers.length) reasons.push('this is a number')
  if (plain.length) reasons.push(`'${plain.join("', '")}' has no toString() method of its own`)
  return reasons
}

/**
 * Accepts objects of classes where a string is wanted, as JavaScript calls their toString(). Without one of their own that
 * is a warning, and so is a number for a method of strings. The arguments are rewritten as strings and checked again, so the other errors of a call are found too.
 */
function acceptStringCasts(name, original, edits, checkAgain, diagnostics) {
  const warnings = [], seen = new Set()
  for (let round = 0; round < MAX_ROUNDS; round++) {
    const program = project.service.getProgram(), source = program.getSourceFile(name)
    const added = []
    for (const diagnostic of diagnostics) {
      if (diagnostic.code !== WRONG_ARGUMENT && diagnostic.code !== NO_OVERLOAD) continue
      for (const argument of wrongArguments(source, diagnostic)) {
        const start = originalOffset(argument.getStart(source), edits), end = originalOffset(argument.end, edits)
        const key = `${start}:${end}`
        const cast = seen.has(key) ? undefined : stringCast(program, argument)
        if (!cast) continue
        seen.add(key)
        added.push({pos: start, end: start, text: '/** @type {string} */ (/** @type {any} */ ('}, {pos: end, end, text: '))'})
        if (cast.length) warnings.push({
          start, end, code: diagnostic.code, warning: true,
          message: `Implicitly cast to string: ${cast.join(', and ')}.`
        })
      }
    }
    if (!added.length) break
    edits = [...edits, ...added].sort((a, b) => a.pos - b.pos || a.end - b.end)
    diagnostics = checkAgain(applyEdits(original, edits))
  }
  return {diagnostics, edits, warnings}
}

// ---- Requests ----

const project = new Workspace()
/** String enums of the project found by earlier checks, by name. */
let projectEnums = new Map()

/**
 * Whether the only complaint is that a string may not be one of the values Google's types list, such as 'ROWS'. JavaScript
 * has no way to say that `{dimension: 'ROWS'}` in a variable keeps its value, so that isn't an error. A wrong value is one.
 */
function isWidenedValue(diagnostic, isGoogles) {
  let last = diagnostic.messageText, depth = 0
  while (typeof last !== 'string' && last.next?.length) {
    // several reasons: one of them may be another problem
    if (last.next.length > 1) return false
    last = last.next[0]
    depth++
  }
  const text = typeof last === 'string' ? last : last.messageText
  const values = /^Type 'string' is not assignable to type '((?:"[^"]*"|undefined|\.\.\. \d+ more \.\.\.)(?: \| (?:"[^"]*"|undefined|\.\.\. \d+ more \.\.\.))*)'\.$/.exec(text)
  if (!values) return false
  // directly on a property, TypeScript says where that is declared
  if (!depth) return (diagnostic.relatedInformation || []).some(it => it.file && isGoogles(it.file.fileName))
  return (values[1].match(/"[^"]*"/g) || []).every(it => isGoogles(undefined, it))
}

/** Gives global variables of a declaration file other types. */
function retype(text, types) {
  for (const [name, type] of Object.entries(types || {})) {
    const declaration = `declare var ${name}:`, start = text.indexOf(declaration)
    if (start < 0) continue
    const end = text.indexOf(';', start)
    text = text.slice(0, start + declaration.length) + ' ' + type + text.slice(end)
  }
  return text
}

function check(request) {
  const typeFiles = readFiles(request.types.filter(isKnownType), request.overlays).map(it => ({...it, text: retype(it.text, request.retyped)}))
  const libraries = request.libraries.map(it => declareLibrary(it.name, readFiles(it.files, request.overlays), typeFiles))
  const files = readFiles(request.project, request.overlays)
  const {parsed, texts, edits} = readSources(files, false)
  const target = files.find(it => it.path === request.file)
  if (!target) return []

  const libraryDeclarations = libraries.flatMap(it => it.declarations)
  for (const it of [...typeFiles, ...libraryDeclarations]) texts.set(it.name, it.text)
  texts.set(DECLARATIONS + 'prototypes.d.ts', prototypeDeclarations(parsed,
    [...libraryDeclarations, ...files.filter(it => !isJs(it.name))].map(it => it.text).concat(libraries.map(it => it.prototypes))))

  const ownTypes = new Set()
  for (const source of parsed) {
    topLevel(source).hidden.forEach(it => ownTypes.add(it))
    for (const match of source.text.matchAll(/@(?:typedef|callback)\s+(?:\{[^@]*\}\s*)?([\w$]+)/g)) ownTypes.add(match[1])
  }
  const aliases = new Map()
  for (const it of libraries) for (const [name, text] of it.aliases) {
    if (!ownTypes.has(name) && !aliases.has(name)) aliases.set(name, text)
  }
  for (const it of libraries) texts.set(`${DECLARATIONS}${it.name}.d.ts`, `${it.namespace}\n${it.prototypes}`)
  texts.set(DECLARATIONS + 'aliases.d.ts', [...aliases.values()].join('\n'))

  const own = stringConstants(parsed)
  const valueOf = name => own.get(name) ?? libraries.map(it => it.enums.get(name)).find(it => it !== undefined)
  const options = {...baseOptions, noEmit: true, strict: request.strict}
  for (const [name] of projectEnums) if (valueOf(name) !== undefined) projectEnums.set(name, valueOf(name))
  let diagnostics
  const run = () => {
    texts.set(DECLARATIONS + 'enums.d.ts', enumDeclarations([...projectEnums].filter(([name]) => !ownTypes.has(name) && !aliases.has(name))))
    project.update(texts, options)
    diagnostics = project.service.getSemanticDiagnostics(target.name)
    return findStringEnums(project.service.getProgram().getSourceFile(target.name), diagnostics, valueOf)
  }
  const before = projectEnums.size
  let program
  // enums of the other files decide what may be passed to their functions
  texts.set(DECLARATIONS + 'enums.d.ts', enumDeclarations(projectEnums))
  project.update(texts, options)
  program = project.service.getProgram()
  if (parsed.some(it => /@(param|type|returns?|property|prop|typedef)\b/.test(it.text))) {
    for (const it of parsed) {
      const source = program.getSourceFile(it.fileName)
      findStringEnums(source, program.getSemanticDiagnostics(source), valueOf).forEach((value, name) => projectEnums.set(name, value))
    }
  }
  if (projectEnums.size === before) diagnostics = project.service.getSemanticDiagnostics(target.name)
  else run()

  const accepted = acceptStringCasts(target.name, target.text, edits.get(target.name) || [], text => {
    texts.set(target.name, text)
    project.update(texts, options)
    return project.service.getSemanticDiagnostics(target.name)
  }, diagnostics)
  diagnostics = accepted.diagnostics
  const fileEdits = accepted.edits
  const source = project.service.getProgram().getSourceFile(target.name)
  const services = new Set(request.services || [])
  const typeNames = new Set(typeFiles.map(it => it.name))
  const isGoogles = (name, value) => name ? typeNames.has(name) : typeFiles.some(it => it.text.includes(value) || it.text.includes(value.replace(/"/g, "'")))
  return diagnostics.filter(it => it.category === ts.DiagnosticCategory.Error && it.start !== undefined).filter(it => {
    const text = source.text.slice(it.start, it.start + it.length)
    if ((it.code === WRONG_ARGUMENT || it.code === NOT_ASSIGNABLE) && isWidenedValue(it, isGoogles)) return false
    // reported by the plugin's own inspection, which can add the import
    if (CANNOT_FIND_NAME.has(it.code) && libraries.some(library => library.members.has(text))) return false
    // @types/google-apps-script declares each advanced service as possibly missing; the manifest turns this one on
    return !(it.code === POSSIBLY_UNDEFINED && services.has(text))
  }).map(it => ({
    start: originalOffset(it.start, fileEdits),
    end: originalOffset(it.start + it.length, fileEdits),
    code: it.code,
    message: ts.flattenDiagnosticMessageText(it.messageText, '\n')
  })).concat(accepted.warnings).sort((a, b) => a.start - b.start)
}

require('readline').createInterface({input: process.stdin}).on('line', line => {
  if (!line.trim()) return
  let id
  let answer
  try {
    const request = JSON.parse(line)
    id = request.id
    answer = {id, diagnostics: check(request)}
  } catch (e) {
    answer = {id, error: String(e?.stack || e)}
  }
  process.stdout.write(JSON.stringify(answer) + '\n')
}).on('close', () => process.exit(0))
