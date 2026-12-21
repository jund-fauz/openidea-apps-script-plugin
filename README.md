# Apps Script Environment for OpenIDEA

Google Apps Script support, switched on per project. The counterpart of the JetBrains plugin
[`apps-script-plugin`](../../../apps-script-plugin). Needs OpenIDEA with plugin API 1.25.

## Use

1. **Tools > Import Apps Script Library...**: give the library the name your scripts call it (`MASTER`) and choose the
   folder or file with its sources. Plugins can only read files of open projects, so open that folder once; a copy is
   kept for when it is closed.
2. **Tools > Enable Apps Script Environment**, or click `GAS` in the status bar. Its menu also switches single
   libraries.
3. Optional: **Create jsconfig.json for Apps Script...**, so that the JavaScript language server knows Apps Script,
   the libraries' types and the globals of other files. The Apps Script types come with the plugin; a copy in the
   project's `node_modules`, or a folder set in Settings > Plugins, is used instead if there is one.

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
- Go to Definition in the library's sources.

Each check can be switched off in Settings > Plugins > Apps Script Environment.

## What it writes

Nothing in your project, except `jsconfig.json` after you confirm it (optional permission `project.write`). clasp only
uploads scripts, HTML and `appsscript.json`. An existing `jsconfig.json` or `tsconfig.json` is never changed. The file
points to a folder on this computer: don't commit it. Generated files and library copies are in the plugin's own folder.

## Development

```bash
cargo test
tests/typescript.sh <typescript package> [<@types/google-apps-script>]   # generated types, in real TypeScript
python assets/bundle-types.py <@types/google-apps-script>   # update the types; then change BUNDLED_NAME
cargo test --release speed -- --ignored --nocapture
openidea-plugin build && openidea-plugin pack
```

Design notes and the parity table (Indonesian): [notes](notes/README.md).
