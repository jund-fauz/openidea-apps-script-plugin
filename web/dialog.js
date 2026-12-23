// Draws the dialog that the plugin's code describes (src/plugin/dialogs.rs), and sends back what was
// entered. The page keeps the changes: closing the dialog drops them.
"use strict";

const root = document.getElementById("dialog");
const send = (op, values) => openidea.postMessage(JSON.stringify({ op, ...values }));
const close = () => openidea.dialog.close();

/** `props`: `class`, `on` with event listeners, attributes that are strings, and properties. */
function el(tag, props = {}, ...children) {
  const e = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (value == null) continue;
    if (key === "class") e.className = value;
    else if (key === "on") for (const [name, fn] of Object.entries(value)) e.addEventListener(name, fn);
    else if (key in e) e[key] = value;
    else e.setAttribute(key, value);
  }
  // Strings become text, never HTML
  e.append(...children.filter((c) => c != null));
  return e;
}

const button = (label, click, props) => el("button", { type: "button", textContent: label, on: { click }, ...props });
const link = (label, click) => button(label, click, { class: "link" });
const text = (value, style = "") => el("div", { class: `text ${style}`, textContent: value });
const row = (...children) => el("div", { class: "row" }, ...children);
const space = () => el("span", { class: "space" });
/** Labels and controls in the cells of a grid. */
const fields = (style, ...cells) =>
  el("div", { class: `fields ${style}` }, ...cells.map((c) => (typeof c === "string" ? el("span", { textContent: c }) : c)));

function choice(type, label, checked, props = {}) {
  const box = el("input", { type, checked, ...props });
  return { box, node: el("label", { class: `choice ${props.disabled ? "off" : ""}`, title: props.title }, box, label) };
}

const ICONS = {
  add: "M8 3v10M3 8h10",
  remove: "M3 8h10",
  edit: "M3 13l.7-3L11 2.7l2.3 2.3L6 12.3z",
  open: "M9 3h4v4M13 3L7 9M11 9v4H3V5h4",
  folder: "M2 4h4l1.5 1.5H14V13H2z",
  file: "M4 2h5l3 3v9H4zM9 2v3h3",
};

function icon(name) {
  const make = (tag, attributes) => {
    const e = document.createElementNS("http://www.w3.org/2000/svg", tag);
    for (const [key, value] of Object.entries(attributes)) e.setAttribute(key, value);
    return e;
  };
  const svg = make("svg", { width: 16, height: 16, viewBox: "0 0 16 16", "aria-hidden": "true" });
  svg.append(make("path", { d: ICONS[name], fill: "none", stroke: "currentColor", "stroke-width": 1.3 }));
  return svg;
}

function tool(name, label, click) {
  const e = button("", click, { title: label, "aria-label": label });
  e.append(icon(name));
  return e;
}

/** The default button, which Enter presses. */
let primary = null;
/** What to do with the answers of the plugin's code while this dialog is shown. */
let answers = {};
let problem = null;

function ok(label, click) {
  primary = button(label, click, { class: "primary" });
  return primary;
}

/** The buttons, below a line for what is wrong. */
function footer(...buttons) {
  problem = text("", "error problem");
  problem.setAttribute("role", "alert");
  return [problem, row(space(), ...buttons)];
}

/**
 * A table whose rows are selected with the mouse and the arrow keys.
 * `columns`: title and width. `cells` gives the cells of a row, as strings or nodes.
 */
function table({ label, columns, header = true, items, cells, empty, multiple = false, select = () => {}, keys = {} }) {
  const body = el("tbody");
  const head = el("thead", {}, el("tr", {}, ...columns.map(([title]) => el("th", { scope: "col", textContent: title }))));
  const sizes = el("colgroup", {}, ...columns.map(([, width]) => el("col", { style: width ? `width: ${width}` : "" })));
  const grid = el("table", { role: "grid", "aria-label": label }, sizes, header ? head : null, body);
  const note = el("div", { class: "empty", textContent: empty });
  const node = el("div", { class: "table", tabIndex: 0 }, grid, note);
  let chosen = new Set();
  let at = -1;
  const mark = () => {
    [...body.children].forEach((tr, i) => tr.setAttribute("aria-selected", String(chosen.has(i))));
    // what it uses may not be there yet
    queueMicrotask(select);
  };
  const choose = (i, event) => {
    const more = multiple && (event?.ctrlKey || event?.metaKey);
    if (multiple && event?.shiftKey && at >= 0) {
      const [from, to] = [Math.min(at, i), Math.max(at, i)];
      chosen = new Set(Array.from({ length: to - from + 1 }, (_, n) => from + n));
    } else {
      if (more && chosen.has(i)) chosen.delete(i);
      else chosen = more ? chosen.add(i) : new Set([i]);
      at = i;
    }
    body.children[i]?.scrollIntoView({ block: "nearest" });
    mark();
  };
  const set = (next, selected = -1) => {
    items = next;
    body.replaceChildren(
      ...items.map((item, i) => {
        const tds = cells(item, i).map((c) => {
          const td = el("td", {}, c);
          if (typeof c === "string") td.title = c;
          else if (c.type === "checkbox") td.className = "box";
          return td;
        });
        return el("tr", { on: { mousedown: (e) => choose(i, e) } }, ...tds);
      }),
    );
    note.hidden = items.length > 0;
    chosen = new Set();
    at = -1;
    if (selected >= 0 && selected < items.length) choose(selected);
    else mark();
  };
  node.addEventListener("keydown", (e) => {
    if (keys[e.key]) {
      e.preventDefault();
      keys[e.key]();
      return;
    }
    const last = items.length - 1;
    const next = { ArrowUp: at - 1, ArrowDown: at + 1, Home: 0, End: last }[e.key];
    if (next === undefined || last < 0) return;
    e.preventDefault();
    choose(Math.min(last, Math.max(0, next)));
  });
  set(items);
  return { node, set, all: () => [...chosen].sort((a, b) => a - b), get: () => (chosen.size === 1 ? [...chosen][0] : -1) };
}

/** A small menu below a toolbar button. */
function menu(owner, entries) {
  const done = () => {
    list.remove();
    document.removeEventListener("mousedown", outside, true);
  };
  const outside = (e) => {
    if (!list.contains(e.target)) done();
  };
  const run = (act) => () => {
    done();
    owner.focus();
    act();
  };
  const list = el("div", { class: "menu", role: "menu" }, ...entries.map(([label, act]) => button(label, run(act), { role: "menuitem" })));
  list.addEventListener("keydown", (e) => {
    const step = { ArrowUp: -1, ArrowDown: 1 }[e.key];
    if (e.key === "Escape" || e.key === "Tab") {
      e.preventDefault();
      done();
      owner.focus();
    } else if (step) {
      e.preventDefault();
      const all = [...list.children];
      all[(all.indexOf(document.activeElement) + step + all.length) % all.length].focus();
    }
  });
  owner.closest(".framed").append(list);
  document.addEventListener("mousedown", outside, true);
  list.firstChild.focus();
}

// ---- The dialogs ----

const dialogs = {
  settings({ project, types, rows }) {
    // The saved names of the libraries that are gone
    const removed = [];
    const names = (but = -1) => rows.filter((_, i) => i !== but).map((r) => r.name);
    const everything = () => ({ rows, removed, types: mode.value });
    const mode = el(
      "select",
      { "aria-label": "TypeScript type checking", on: { change: () => changed() } },
      el("option", { value: "off", textContent: "Off" }),
      el("option", { value: "on", textContent: "On" }),
      el("option", { value: "strict", textContent: "Strict (every parameter needs a type, null and undefined are checked)" }),
    );
    mode.value = types;
    const saved = JSON.stringify(everything());
    const apply = button("Apply", () => wait("apply"), { disabled: true });
    const changed = () => (apply.disabled = JSON.stringify(everything()) === saved);
    const wait = (op) => {
      problem.textContent = "";
      primary.disabled = toggle.disabled = apply.disabled = true;
      send(op, everything());
    };

    const status = project?.enabled
      ? el("span", { class: "good", textContent: `Enabled (${project.active} active)` })
      : el("span", { class: "grey", textContent: project ? "Disabled" : "No project is open" });
    const toggle = button(project?.enabled ? "Disable Environment" : "Enable Environment", () => wait("toggle"), {
      disabled: !project,
    });
    const base = el("input", { type: "text", readOnly: true, value: project?.base ?? "", style: "width: 34em", "aria-label": "Base types library" });

    const buttons = [
      button("Add / Import...", () => send("add", { names: names() })),
      button("Edit...", () => edit()),
      button("Import Existing...", () => send("import", { names: names() }), { disabled: !project }),
      button("Remove", () => remove()),
    ];
    const edit = () => {
      const index = all.get();
      if (index >= 0) send("edit", { index, row: rows[index], names: names(index) });
    };
    const remove = () => {
      const index = all.get();
      if (index >= 0) send("remove", { index, row: rows[index] });
    };
    const all = table({
      label: "Managed Apps Script Libraries",
      columns: [["Auto-Enable", "92px"], ["Name"], ["Visibility", "80px"], ["Files", "120px"], ["Active in Project", "120px"], ["Version in Project", "140px"]],
      items: rows,
      cells: (r) => [
        el("input", {
          type: "checkbox",
          checked: r.auto,
          tabIndex: -1,
          "aria-label": `Automatically enable ${r.name}`,
          on: {
            change: (e) => {
              r.auto = e.target.checked;
              changed();
            },
          },
        }),
        r.name,
        "Global",
        r.files,
        r.active ? "Active" : "Inactive",
        r.version,
      ],
      empty: "No libraries",
      select: () => (buttons[1].disabled = buttons[3].disabled = all.get() < 0),
      keys: {
        " ": () => {
          const index = all.get();
          if (index < 0) return;
          rows[index].auto = !rows[index].auto;
          all.set(rows, index);
          changed();
        },
        Delete: remove,
      },
    });
    answers = {
      library({ index, row }) {
        if (index == null) index = rows.push(row) - 1;
        else rows[index] = row;
        all.set(rows, index);
        changed();
      },
      libraries({ rows: more }) {
        rows.push(...more);
        all.set(rows, rows.length - 1);
        changed();
      },
      removed({ index }) {
        const [gone] = rows.splice(index, 1);
        if (gone.from != null) removed.push(gone.from);
        all.set(rows);
        changed();
      },
      problem: () => {
        primary.disabled = false;
        toggle.disabled = !project;
        changed();
      },
    };
    return [
      fields(
        "",
        "Current project:",
        row(status, toggle),
        "Base types library:",
        row(base, project ? el("span", { class: "good", textContent: "Installed" }) : null),
        "Library versions:",
        row("Taken from appsscript.json, downloaded with clasp", button("Set Up clasp...", () => send("clasp"), { disabled: !project })),
        "TypeScript type checking:",
        row(mode, button("Checks and Hints...", () => send("checks"))),
      ),
      text("Managed Apps Script Libraries (checked = auto-enable when Apps Script environment is enabled):"),
      el("div", { class: "side fill" }, el("div", { class: "framed fill" }, all.node), el("div", { class: "buttons" }, ...buttons)),
      ...footer(ok("OK", () => wait("save")), button("Cancel", close), apply),
    ];
  },

  library({ row: library, index, names }) {
    const name = el("input", { type: "text", value: library.name, spellcheck: false, autofocus: true, id: "name" });
    const fixed = "OpenIDEA plugins keep their libraries for all projects";
    const visibility = [
      choice("radio", "Project", false, { name: "visibility", disabled: true, title: fixed }),
      choice("radio", "Global", true, { name: "visibility", disabled: true, title: fixed }),
    ];
    const auto = choice("checkbox", "Automatically enable when Apps Script environment is enabled", library.auto);
    const draft = () => ({ index, names, row: { ...library, name: name.value, auto: auto.box.checked } });

    // Checked from the first OK on, as in the IDE's own dialogs
    let checking = false;
    const check = () => checking && send("check", draft());
    name.addEventListener("input", check);

    const removeFiles = () => {
      const gone = files.all();
      if (!gone.length) return;
      library.entries = library.entries.filter((_, i) => !gone.includes(i));
      files.set(library.entries);
      check();
    };
    const addFile = tool("add", "Add", () =>
      menu(addFile, [
        ["Attach Files...", () => send("attach-file", draft())],
        ["Attach Directories...", () => send("attach-folder", draft())],
      ]),
    );
    const removeFile = tool("remove", "Remove", removeFiles);
    const files = table({
      label: "Files",
      columns: [["Name"], ["Type", "120px"]],
      multiple: true,
      items: library.entries,
      cells: (e) => {
        const shown = el("span", { title: e.path }, icon(e.dir ? "folder" : "file"), e.name);
        return [shown, e.dir ? "" : "Debug"];
      },
      empty: "No files",
      select: () => (removeFile.disabled = !files.all().length),
      keys: { Delete: removeFiles },
    });

    const withUrl = (op) => () => {
      if (op !== "add-url" && urls.get() < 0) return;
      send(op, { urls: library.urls, index: urls.get() < 0 ? null : urls.get() });
    };
    const removeUrl = () => {
      if (urls.get() < 0) return;
      library.urls.splice(urls.get(), 1);
      urls.set(library.urls);
    };
    const openUrl = () => urls.get() >= 0 && send("open", { text: library.urls[urls.get()] });
    const urlTools = [tool("remove", "Remove", removeUrl), tool("edit", "Edit", withUrl("edit-url")), tool("open", "Open in Browser", openUrl)];
    const urls = table({
      label: "Documentation URLs",
      columns: [["URL"]],
      header: false,
      items: library.urls,
      cells: (url) => [url],
      empty: "No documentation URLs",
      select: () => urlTools.forEach((t) => (t.disabled = urls.get() < 0)),
      keys: { Delete: removeUrl },
    });

    answers = {
      entries({ entries }) {
        library.entries = entries;
        files.set(entries);
        check();
      },
      urls({ urls: next }) {
        const at = next.length === library.urls.length ? urls.get() : next.length - 1;
        library.urls = next;
        urls.set(next, at);
      },
      problem: ({ text }) => (primary.disabled = checking && Boolean(text)),
    };
    const framed = (tools, list, style) =>
      el("div", { class: "framed", style }, el("div", { class: "toolbar", role: "toolbar" }, ...tools), list.node);
    return [
      fields(
        "library",
        el("label", { htmlFor: "name", textContent: "Name:" }),
        el("div", { class: "wide row" }, name),
        "Framework type:",
        el("select", { disabled: true, "aria-label": "Framework type" }, el("option", { textContent: "<Custom>" })),
        "Version:",
        el("input", { type: "text", disabled: true, "aria-label": "Version" }),
        "Visibility:",
        el("div", { class: "wide row" }, ...visibility.map((v) => v.node)),
      ),
      auto.node,
      framed([addFile, removeFile], files, "flex: 65"),
      text("Documentation URLs"),
      framed([tool("add", "Add", withUrl("add-url")), ...urlTools], urls, "flex: 35"),
      ...footer(
        ok("OK", () => {
          checking = true;
          send("done", draft());
        }),
        button("Cancel", close),
      ),
    ];
  },

  import({ rows }) {
    const boxes = [];
    const list = table({
      label: "Libraries",
      columns: [["Library"]],
      header: false,
      items: rows,
      cells: (r, i) => {
        const c = choice("checkbox", `${r.name} (${r.version})`, false, { tabIndex: -1 });
        boxes[i] = c.box;
        return [c.node];
      },
      empty: "",
      keys: { " ": () => list.get() >= 0 && boxes[list.get()].click() },
    });
    list.set(rows, 0);
    const auto = choice("checkbox", "Automatically enable imported libraries when Apps Script environment is enabled", true);
    const use = () => send("imported", { rows: rows.filter((_, i) => boxes[i].checked), auto: auto.box.checked });
    return [
      text("Select libraries of appsscript.json to manage with Apps Script Environment:"),
      el("div", { class: "framed fill" }, list.node),
      auto.node,
      ...footer(ok("OK", use), button("Cancel", close)),
    ];
  },

  clasp({ install, login }) {
    const status = el("span", { role: "status" });
    const check = () => {
      status.className = "grey";
      status.textContent = "Checking...";
      send("check-clasp");
    };
    const copies = new Map();
    const command = (value) => {
      const field = el("input", { type: "text", readOnly: true, value, "aria-label": "Command" });
      const note = el("span", { class: "grey" });
      copies.set(value, { field, note });
      return el("div", { class: "command row" }, field, button("Copy", () => send("copy", { text: value }), { "aria-label": `Copy ${value}` }), note);
    };
    answers = {
      status({ text, ok }) {
        status.className = ok ? "good" : "error";
        status.textContent = text;
      },
      copied({ text, ok }) {
        for (const { note } of copies.values()) note.textContent = "";
        const { field, note } = copies.get(text);
        note.textContent = ok ? "Copied" : "Press Ctrl+C to copy";
        if (!ok) {
          field.focus();
          field.select();
        }
      },
      problem({ text }) {
        problem.textContent = "";
        answers.status({ text, ok: false });
      },
    };
    const nodes = [
      text("The plugin uses clasp, Google's Apps Script command line tool, to list the versions of a library and download the one your project uses."),
      row("Status:", status, button("Check Again", check)),
      el("hr"),
      fields(
        "steps",
        "1.",
        row("Install Node.js 20 or newer, if you do not have it.", link("nodejs.org", () => send("node"))),
        "2.",
        "Install or update clasp in a terminal:",
        command(install),
        "3.",
        row("Turn on the Google Apps Script API for your account.", link("Open Apps Script settings", () => send("api"))),
        "4.",
        "Log in with an account that can open the library:",
        command(login),
      ),
      row(
        text("If clasp is still not found after installing it, clear its permission and allow it again.", "grey"),
        link("Open permissions", () => send("permissions")),
      ),
      el("div", { class: "fill" }),
      ...footer(ok("Close", close)),
    ];
    check();
    return nodes;
  },
};

function show(dialog) {
  answers = {};
  primary = null;
  root.replaceChildren(...dialogs[dialog.kind](dialog).filter(Boolean));
  (root.querySelector("[autofocus]") ?? primary)?.focus();
}

document.addEventListener("keydown", (e) => {
  if (e.key !== "Enter" || e.isComposing || e.target.matches("button, select")) return;
  if (primary && !primary.disabled) primary.click();
});

openidea.onMessage((json) => {
  const message = JSON.parse(json);
  switch (message.op) {
    case "show":
      return show(message.dialog);
    case "close":
      return close();
    case "problem":
      if (problem) problem.textContent = message.text ?? "";
  }
  answers[message.op]?.(message);
});

send("get");
