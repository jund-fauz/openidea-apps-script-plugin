# Apps Script Environment for OpenIDEA

Google Apps Script support, switched on per project. The successor of the abandoned WebStorm plugin
[`app-script-toggle-plugin`](https://github.com/jund-fauz/app-script-toggle-plugin). Needs OpenIDEA with plugin API 1.26
(0.1.63, or a nightly from 2026-12-22 on).

## Use

1. Install [clasp](https://github.com/google/clasp) 3 or newer, log in, and allow the plugin to run it.
   **Tools > Apps Script Environment > Set Up clasp...** shows what is missing, and stays open while you follow its steps.
2. **Tools > Apps Script Environment > Enable Apps Script Environment**, or click `GAS` in the status bar. The JavaScript
   language server then knows Apps Script, the libraries' types and the globals of other files. The menu switches the
   Apps Script types and each library on their own.

The libraries in `appsscript.json` are imported by themselves, under the names your scripts call them: the version it
names, or the latest code (HEAD). While you work on scripts, HEAD is downloaded again in the background, at most every 5
minutes, and read again only if it changed; **Refresh HEAD Libraries** does that now. **Import Libraries from appsscript.json**
also downloads the latest code, and brings back libraries you removed or switched off. **Change Library Version...** picks
another version, or HEAD, and writes it to `appsscript.json`. The old version is used until the new one is downloaded.

Switching on a library that `appsscript.json` doesn't list adds it there: choose the version, or HEAD. The script ID comes
from your other projects, or the `.clasp.json` of the library's attached folder; else the plugin asks for it. Switching a
library off leaves `appsscript.json` as it is. Libraries set to **Don't Enable Automatically** stay off when the environment is switched on.

**Advanced Google Services...** turns on services such as the Drive or Sheets API, like **Services** in the Apps Script
editor: tick one, and choose its version and identifier. Unticking removes it. OK writes them to `appsscript.json`. A
script with a Google Cloud project of its own also needs the API enabled in that project. A service that is used, such as
`Drive.Files`, without being in `appsscript.json` is an error, with a quick fix that adds it
(`// noinspection AppsScriptMissingAdvancedService` hides it).

**Configure Apps Script Environment...** (also a button in Settings > Plugins > Apps Script Environment) shows the
project's status and a table of the libraries. Tick **Active in Project** to use a library, and choose its version with
**Version...**. Add, edit, import or remove them there; nothing is saved before OK or
**Apply**. Files and folders of open projects can be attached several at a time. To
use a library's local files while it is on HEAD, or its `.d.ts` files, choose **Edit...** and attach its folder. Plugins can only read files of open projects, so open that folder as a project once; a copy is kept.

The Apps Script types come with the plugin: `@types/google-apps-script`, with the newer Sheets and Drive schemas and
fields of [`@jund-fauz/google-apps-script-types`](https://jsr.io/@jund-fauz/google-apps-script-types) added; a copy in the project's `node_modules` is used instead if there is
one.

A project with a `jsconfig.json` or `tsconfig.json` of its own only knows what that file says. Enabling the environment
shows the `extends` line that adds the types to it. Versions before 0.8.0 made a `jsconfig.json`: delete it.

`.gs` files need to be mapped to JavaScript in Settings > File Types.

## Features

- Completion of library names, which adds or extends `const { name } = MASTER`; of `MASTER.` members; and of names
  other files of the project declare.
- Problems with quick fixes: library names that aren't imported, and imports no file uses. Optimize Imports removes,
  merges and sorts them; **Add all missing imports** adds what is missing, also in Code Cleanup.
- Hover on library names that aren't imported yet.
- Problems of files that aren't open too, except those of the TypeScript compiler.
- `// noinspection AppsScriptMissingLibraryImport` (or `AppsScriptJSDocStringEnum`, `AppsScriptFlattenedRest`, `ALL`)
  hides the plugin's own problems in the statement below it, or in the whole file at its top, followed by an empty line.
- JavaScript as Apps Script has it: functions up to ES2025, such as `toSorted`, `Object.groupBy` and `Set.union`, but syntax
  only up to ES2020. Newer syntax (`??=`, class fields, `#private`, `1_000`) is an error in the files clasp pushes, except
  modules, which a build tool turns into scripts. This has no setting of its own: it is on while the environment is.
- Type checking with the TypeScript compiler: open `.js` and `.gs` files are checked against their JSDoc, Google's
  services, the libraries and the script's other files. Errors have TypeScript's codes, such as `TS2322`.
  An object of a class may be passed as a string: with a `toString()` of its own without a problem, else with a warning.
  So may a number for a method of strings such as `replaceAll`, with a warning.
- JSDoc string enums: in `{MergeAll|MergeVertically}` names nothing declares are strings, and names of string constants
  stand for their value. Values are completed and checked.
- Rest parameters their function flattens (`items.flat()`) accept arrays; wrong items and unknown keys are reported, and
  keys completed.
- The spreadsheet and sheets `createRequest(...)` opens, above the function. A click lists all of them.
- Go to Definition in the library's sources. They are checked like the project's own files.

Each check can be switched off in Settings > Plugins > Apps Script Environment > Checks and Hints.
Type checking is set in **Configure Apps Script Environment...**, for all projects: Off, On (default) or Strict, which
also reports missing types and possible `null`.

Type checking needs [Node.js](https://nodejs.org/en/download), the permission to run it, and the Apps Script types
switched on. It uses the TypeScript that OpenIDEA installs for its JavaScript language server, or else the one in the
project's `node_modules`.

## Permissions

- `project.structure` (high risk) gives the types and libraries to the language server. It needs a trusted project.
- `process:clasp` (optional, high risk) downloads the libraries `appsscript.json` names, and lists their versions.
- `process:node` (optional, high risk) runs the type checker, one process per project.
- `project.write` (optional, high risk) writes the libraries and advanced services you choose, and their versions, to `appsscript.json`.
- `editor.write` (optional) runs Optimize Imports; `clipboard` (optional) copies the commands that set up clasp.

The plugin itself makes no network requests.

## What it writes

In the project, only the libraries, advanced services and versions you choose, in `appsscript.json`. Generated files, library copies and downloaded versions
are in the plugin's own folder. An `extends` line points to that folder on this computer: don't commit it.

## Development

```bash
cargo test
node tests/checker.cjs [<typescript.js>]   # the type checker, in real Node.js; by default with OpenIDEA's TypeScript
tests/typescript.sh <typescript package> [<@types/google-apps-script>]   # generated types, in real TypeScript
python assets/bundle-es2025.py <typescript package, 6.0 or newer>   # update the types of ES2025
python assets/bundle-types.py <@types/google-apps-script> [<version on JSR>]   # update the types; then change BUNDLED_NAME and BUNDLED_LABEL
cargo test --release speed -- --ignored --nocapture
openidea-plugin build && openidea-plugin pack
```

Design notes and the parity table (Indonesian): [notes](notes/README.md).
