#!/usr/bin/env bash
# The cleanliness rules that no linter checks: clippy and oxlint already refuse debug output, TODOs in
# TypeScript and silenced lints without a reason, knip unused files and exports, cargo-shear unused crates.
# Looks at the files git tracks or would track. Every finding is printed with its rule; any finding fails the run.
set -uo pipefail
shopt -s lastpipe

cd "$(git -C "$(dirname "$0")" rev-parse --show-toplevel)"
failed=0

rule() {
    local name=$1 found
    found=$(cat)
    if [[ -n $found ]]; then
        printf '== %s\n%s\n\n' "$name" "$found"
        failed=1
    fi
}

# A patch quotes lines of other files, which this check reads where they live.
git grep --untracked -nIwP 'TODO|FIXME|XXX|HACK' -- . ':!*.ts' ':!*.tsx' ':!*.md' ':!*.lock' ':!package-lock.json' \
    ':!*.patch' ':!.agents' ':!scripts/check-clean.sh' |
    rule 'TODO and FIXME notes belong in a task, not in the code'

{
    git grep --untracked -nP '^\s*//([^/!].*)?[;{]\s*$|^\s*//\s*\}\s*$' -- '*.rs' '*.ts' '*.tsx'
    git grep --untracked -nP '^\s*//\s*(let\s+(mut\s+)?\w+\s*[:=]|(pub\s+)?(async\s+)?fn\s+\w+\s*[<(]|(pub\s+)?(struct|enum|impl|mod|use)\s+[A-Za-z_]\w*.*[;{]|(const|let)\s+\w+\s*=|(import|export)\s.*\sfrom\s)' \
        -- '*.rs' '*.ts' '*.tsx'
    git grep --untracked -nP '/\*.*;\s*\*/|\{/\*\s*<' -- '*.css' '*.tsx'
} | sort -u | rule 'Commented-out code: delete it, git keeps the history'

git ls-files --cached --others --exclude-standard src packages resources/js | grep -E '(^|/)(utils|helpers?|common)(/|\.[a-z]+$)' |
    grep -v '/tests/common/' |
    rule 'Name a module after what it does, not utils, helpers or common (tests/common is the Rust convention)'

git grep --untracked -nP '(^|[^-[:alnum:]])max-w-' -- 'resources/js/pages' |
    rule 'Pages span the layout'"'"'s full width: no max-w-* in a page, use the shared components'

exit $failed
