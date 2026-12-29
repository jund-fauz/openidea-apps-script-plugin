#!/usr/bin/env bash
# Claude Code PreToolUse hook: refuses commits, tags, releases, pull requests
# and pushes that carry AI attribution. Exit code 2 blocks the tool call.

input=$(cat)
pattern='co-authored-by:[^<]{0,80}(claude|anthropic)[^<]{0,40}<|noreply@anthropic\.com|generated (with|by) \[?claude|claude\.ai/code/session|claude-session:'

block() {
  echo "Blocked: $1 contains AI attribution, which this repository forbids. Remove it and retry. If the text only appears in a search or check, run that as a separate command." >&2
  exit 2
}

has_attribution() { grep -qiE "$pattern"; }

# GitHub MCP tools: check the whole call.
if printf '%s' "$input" | grep -qE '"tool_name" *: *"mcp__'; then
  printf '%s' "$input" | has_attribution && block "this GitHub call"
  exit 0
fi

writes='git(\.exe)? ([^|;&]* )?(commit|commit-tree|tag|merge|notes)([^a-z-]|$)|gh(\.exe)? (pr|release|issue|api)([^a-z-]|$)'
if printf '%s' "$input" | grep -qE "$writes"; then
  printf '%s' "$input" | has_attribution && block "this command"

  # Messages read from a file: git commit -F <file>, gh pr create --body-file <file>.
  while IFS= read -r file; do
    [ -f "$file" ] && has_attribution < "$file" && block "$file"
  done < <(printf '%s' "$input" | sed 's#\\\\#/#g; s#\\"#"#g' \
    | grep -oE -e '(-F|--file|--body-file|--notes-file)[ =]("[^"]+"|'"'[^']+'"'|[^ "\\;&|]+)' \
    | sed -E "s/^(-F|--file|--body-file|--notes-file)[ =]//; s/^[\"']//; s/[\"']\$//")
fi

# Last gate: commits that are not on any remote yet.
if printf '%s' "$input" | grep -qE 'git(\.exe)? ([^|;&]* )?push([^a-z-]|$)'; then
  git log -n 200 --format=%B HEAD --not --remotes 2>/dev/null | has_attribution && block "an unpushed commit"
fi

exit 0
