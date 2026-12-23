# Apps Script Environment for OpenIDEA

Google Apps Script support, switched on per project. The counterpart of the JetBrains plugin
[`app-script-toggle-plugin`](https://github.com/jund-fauz/app-script-toggle-plugin). Needs OpenIDEA with plugin API 1.25.

## Use

1. Install [clasp](https://github.com/google/clasp) 3 or newer, log in, and allow the plugin to run it.
   **Tools > Set Up clasp...** lists what is missing.
2. **Tools > Enable Apps Script Environment**, or click `GAS` in the status bar. This also creates `jsconfig.json`, so
   that the JavaScript language server knows Apps Script, the libraries' types and the globals of other files. The menu
   switches the Apps Script types and each library on their own.

The libraries in `appsscript.json` are imported by themselves, under the names your scripts call them: the version it
names, or the latest code (HEAD), which is downloaded again in every session. **Import Libraries from appsscript.json**
downloads the latest code now, and brings back libraries you removed or switched off. **Change Library Version...** picks
another version, or HEAD, and writes it to `appsscript.json`.

To use a library's local files while it is on HEAD, or its `.d.ts` files, attach its folder in **Configure Apps Script
Environment...**. Plugins can only read files of open projects, so open that folder as a project once; a copy is kept.

The Apps Script types come with the plugin; a copy in the project's `node_modules`, or a folder set in Settings >
Plugins, is used instead if there is one.

`.gs` files need to be mapped to JavaScript in Settings > File Types.

## Features

- Completion of library names, which adds or extends `const { name } = MASTER`; of `MASTER.` members; and of names
  other files of the project declare.
- Problems with quick fixes: library names that aren't imported, and imports no file uses. Optimize Imports removes,
  merges and sorts them.
- JSDoc string enums: in `{MergeAll|MergeVertically}` names nothing declares are strings, and names of string constants
  stand for their value. Values are completed and checked.
- Rest parameters their function flattens (`items.flat()`) accept arrays; wrong items and unknown keys are reported, and
  keys completed.
- The spreadsheet and sheets `createRequest(...)` opens, above the function.
- Go to Definition in the library's sources. They are checked like the project's own files.

Each check can be switched off in Settings > Plugins > Apps Script Environment.

## Permissions

- `process:clasp` (optional, high risk) downloads the libraries `appsscript.json` names, and lists their versions.
- `project.write` (optional, high risk) writes the two files below.
- `editor.write` (optional) runs Optimize Imports; `clipboard` (optional) copies the commands that set up clasp.

The plugin itself makes no network requests.

## What it writes

With the optional permission `project.write`: `jsconfig.json` when the environment is enabled, and the version you choose
in `appsscript.json`. clasp only uploads scripts, HTML and `appsscript.json`. A `jsconfig.json` or `tsconfig.json` of
your own is never changed; the notification shows the line to add. The generated file points to a folder on this
computer: don't commit it. Turning the environment off leaves the file, as plugins can't delete one, but empties what it
points to. Generated files, library copies and downloaded versions are in the plugin's own folder.

## Development

```bash
cargo test
tests/typescript.sh <typescript package> [<@types/google-apps-script>]   # generated types, in real TypeScript
python assets/bundle-types.py <@types/google-apps-script>   # update the types; then change BUNDLED_NAME
cargo test --release speed -- --ignored --nocapture
openidea-plugin build && openidea-plugin pack
```

Design notes and the parity table (Indonesian): [notes](notes/README.md).
