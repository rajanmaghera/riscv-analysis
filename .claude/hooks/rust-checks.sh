#!/usr/bin/env bash
# Stop hook: when Claude finishes a turn, format the workspace with
# `cargo fmt --all` and run `cargo clippy --workspace --all-targets`
# (the same check CI runs). If clippy reports errors, the stop is blocked
# and the errors go back to Claude to fix. If Claude was already sent back
# once in this turn, they are only shown, so the hook cannot loop.
set -u

input=$(cat)
cd "${CLAUDE_PROJECT_DIR:-.}" || exit 0
export PATH="$HOME/.cargo/bin:$PATH"
command -v cargo >/dev/null 2>&1 || exit 0

already_continued=$(jq -r '.stop_hook_active // false' <<<"$input")

# Checksums of the Rust files, to name the ones cargo fmt rewrites.
rust_sums() { git ls-files -z --cached --others --exclude-standard -- '*.rs' | xargs -0 -r md5sum; }
before=$(rust_sums)
cargo fmt --all >/dev/null 2>&1
after=$(rust_sums)
formatted=$(comm -13 <(sort <<<"$before") <(sort <<<"$after") | awk '{print $2}' | paste -sd ' ' -)

clippy_output=$(cargo clippy --workspace --all-targets --message-format=short 2>&1)
if [ $? -eq 0 ]; then
    if [ -n "$formatted" ]; then
        jq -n --arg files "$formatted" '{systemMessage: ("cargo fmt reformatted: " + $files)}'
    fi
    exit 0
fi

errors=$(grep -E '^[^ ]+:[0-9]+:[0-9]+: error' <<<"$clippy_output" | sort -u | head -40)
[ -n "$errors" ] || errors=$(tail -20 <<<"$clippy_output")
count=$(grep -c . <<<"$errors")

if [ "$already_continued" = "true" ]; then
    jq -n --arg n "$count" \
        '{systemMessage: ("cargo clippy --workspace --all-targets still reports " + $n + " error(s) after a fix attempt.")}'
    exit 0
fi

reason="cargo clippy --workspace --all-targets (the CI check) reports errors. Fix them, then finish:
$errors"
[ -n "$formatted" ] && reason="cargo fmt reformatted: $formatted
$reason"
jq -n --arg reason "$reason" '{decision: "block", reason: $reason}'
