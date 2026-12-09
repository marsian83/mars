#!/usr/bin/env bash
set -u
cd "$(dirname "$0")/.."
status=0
while IFS= read -r file; do
  lines=$(wc -l <"$file")
  if ((lines > 500)); then
    echo "$file: $lines lines (limit 500; split it by subfolder)"
    status=1
  elif ((lines > 400)); then
    echo "$file: $lines lines (aim for 400 or fewer)"
  fi
done < <(find . \( -name target -o -name build \) -prune -o \( -name 'CONTEXT*.md' -o -name 'AGENTS.md' -o -name '*-RULES.md' \) -print)
exit $status
