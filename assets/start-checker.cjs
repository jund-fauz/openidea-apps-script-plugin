'use strict'
/*
 * Starts checker.cjs, the type checker of the WebStorm plugin, with a TypeScript that has a JavaScript API:
 *   node start-checker.cjs <checker.cjs> [<typescript.js>]
 * Without the second argument it is the one OpenIDEA installed for its language server, or else the project's own.
 */
const fs = require('fs')
const os = require('os')
const path = require('path')

const [checker, given] = process.argv.slice(2)
const home = os.homedir()
const data = process.platform === 'win32' ? process.env.LOCALAPPDATA || path.join(home, 'AppData', 'Local')
  : process.platform === 'darwin' ? path.join(home, 'Library', 'Application Support')
    : process.env.XDG_DATA_HOME || path.join(home, '.local', 'share')
const tools = path.join(data, 'ai.l0ng.openidea', 'tools', 'node_modules')
const typescript = [
  given,
  path.join(tools, 'typescript', 'lib', 'typescript.js'),
  path.join(tools, '@vtsls', 'language-service', 'node_modules', 'typescript', 'lib', 'typescript.js'),
  path.join(process.cwd(), 'node_modules', 'typescript', 'lib', 'typescript.js')
].find(it => it && fs.existsSync(it))

if (!typescript) {
  process.stdout.write(JSON.stringify({fatal: 'TypeScript was not found. Open a JavaScript file and let OpenIDEA install its language server'}) + '\n')
  process.exitCode = 1
} else {
  process.argv[2] = typescript
  require(checker)
}
