#!/usr/bin/env bash
# Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later.
#
# Stops API keys, tokens, private keys and personal details from reaching Git.
#   tools/check-secrets.sh          checks what is staged (the pre-commit hook)
#   tools/check-secrets.sh --all    checks every tracked file (CI)
# Words of your own to block (your e-mail address, say) go one per line in
# .git/info/private-words, which Git never commits or pushes.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

cached=(--cached)
[[ "${1:-}" == "--all" ]] && cached=()

# Files that should never be in the repository at all.
bad_names='(^|/)(\.env(\..*)?|.*\.(key|pem|p12|pfx|keystore|jks)|id_(rsa|ed25519|ecdsa)|credentials\.json|secrets\.json|\.npmrc|\.lumo/.*)$'
if [[ ${#cached[@]} -gt 0 ]]; then
  files=$(git diff --cached --name-only --diff-filter=ACMR)
else
  files=$(git ls-files)
fi
found=0
if names=$(grep -E "$bad_names" <<<"$files" | grep -vE '(^|/)\.env\.example$'); then
  echo "Blocked file(s), these must not be committed:"; echo "$names" | sed 's/^/  /'; found=1
fi

# Content that looks like a secret. Each pattern is a kind of key or token.
patterns=(
  'sk-ant-[A-Za-z0-9_-]{20,}'                 # Anthropic
  'sk-(proj-|or-v1-)?[A-Za-z0-9_-]{32,}'      # OpenAI / OpenRouter
  'gh[pousr]_[A-Za-z0-9]{30,}'                # GitHub tokens
  'github_pat_[A-Za-z0-9_]{30,}'
  'AKIA[0-9A-Z]{16}'                          # AWS
  'AIza[0-9A-Za-z_-]{35}'                     # Google
  'xox[abpr]-[A-Za-z0-9-]{10,}'               # Slack
  '-----BEGIN [A-Z ]*PRIVATE KEY-----'
  'dW50cnVzdGVkIGNvbW1lbnQ6IHJzaWduIGVuY3J5'  # Tauri/minisign secret key file (base64)
  'untrusted comment: (rsign|minisign) encrypted secret key'
  '(api[_-]?key|secret|token|password)["'"'"']?[[:space:]]*[:=][[:space:]]*["'"'"'][A-Za-z0-9_./+=-]{20,}["'"'"']'
)
if [[ -f .git/info/private-words ]]; then
  while IFS= read -r w; do
    [[ -n "$w" && "$w" != \#* ]] && patterns+=("$(printf '%s' "$w" | sed 's/[][\.*^$|+?(){}]/\\&/g')")
  done < .git/info/private-words
fi

# This script and its hook may name the patterns; nothing else may match them.
args=()
for p in "${patterns[@]}"; do args+=(-e "$p"); done
if hits=$(git grep "${cached[@]}" -nIiE "${args[@]}" -- . ':!tools/check-secrets.sh' 2>/dev/null); then
  echo "Possible secret or personal detail (file:line, value hidden):"
  cut -d: -f1,2 <<<"$hits" | sed 's/^/  /'
  found=1
fi

if [[ $found == 1 ]]; then
  echo
  echo "Nothing was committed. Remove the value (keep keys in your environment or in"
  echo "~/.lumo, outside the repository), then try again."
  exit 1
fi
echo "check-secrets: no secrets found"
