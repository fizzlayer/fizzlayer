#!/usr/bin/env bash
# Fail when a change is bigger than one reviewable pull request.
#
#   bash scripts/check-pr-size.sh [BASE]
#
# BASE defaults to origin/main. The diff is BASE...HEAD, so only this
# branch's commits count. Limits: 500 changed lines (added plus deleted) and
# 12 files. Paths marked `linguist-generated` in .gitattributes (lockfiles and
# pre-rendered pages) are left out of both counts. Split a larger change into
# several pull requests. See CONTRIBUTING.md.
set -euo pipefail

max_lines="${PR_MAX_LINES:-500}"
max_files="${PR_MAX_FILES:-12}"
base="${1:-origin/main}"

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

if ! merge_base="$(git merge-base "$base" HEAD 2>/dev/null)"; then
  printf 'check-pr-size: cannot find a merge base with %s. Fetch it first.\n' "$base" >&2
  exit 1
fi

lines=0
files=0
skipped=0
# --no-renames counts a rename as a deletion and an addition, so a moved file
# cannot hide its contents. Binary files show "-" and count as zero lines.
while IFS=$'\t' read -r added deleted path; do
  [ -n "$path" ] || continue
  if [ "$(git check-attr linguist-generated -- "$path" | sed 's/.*: //')" = "true" ]; then
    skipped=$((skipped + 1))
    continue
  fi
  files=$((files + 1))
  [ "$added" = "-" ] && added=0
  [ "$deleted" = "-" ] && deleted=0
  lines=$((lines + added + deleted))
done < <(git diff --numstat --no-renames "$merge_base" HEAD)

printf 'check-pr-size: %d changed lines in %d files (limits %d and %d); %d generated files not counted.\n' \
  "$lines" "$files" "$max_lines" "$max_files" "$skipped"

status=0
if [ "$lines" -gt "$max_lines" ]; then
  printf 'check-pr-size: %d changed lines is over the %d-line limit.\n' "$lines" "$max_lines" >&2
  status=1
fi
if [ "$files" -gt "$max_files" ]; then
  printf 'check-pr-size: %d files is over the %d-file limit.\n' "$files" "$max_files" >&2
  status=1
fi
if [ "$status" -ne 0 ]; then
  printf 'Split this change into smaller pull requests. See CONTRIBUTING.md.\n' >&2
fi
exit "$status"
