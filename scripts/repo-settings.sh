#!/usr/bin/env bash
# Apply the GitHub settings a public, contribution-friendly Tracker needs.
#
# Branch protection is only free on a PUBLIC repository. On a private repository without GitHub Pro
# the protection call fails with "Upgrade to GitHub Pro or make this repository public".
#
# Usage: ./scripts/repo-settings.sh [owner/repo]     (default: Ad019El/usage-tracker)
set -euo pipefail

REPO="${1:-Ad019El/usage-tracker}"

echo "→ repository metadata"
gh api -X PATCH "repos/$REPO" \
  -f description="Usage limits for Claude Code, Codex and Cursor, in your tray. Windows, WSL and Linux. Free and MIT." \
  -f homepage="https://tracker.quietbuilds.com" \
  -F has_issues=true \
  -F has_wiki=false \
  -F has_projects=false \
  -F delete_branch_on_merge=true \
  -F allow_squash_merge=true \
  -F allow_merge_commit=false \
  -F allow_rebase_merge=true \
  -f squash_merge_commit_title=PR_TITLE \
  -f squash_merge_commit_message=PR_BODY \
  >/dev/null

echo "→ topics"
gh api -X PUT "repos/$REPO/topics" \
  -f names[]="claude-code" -f names[]="codex" -f names[]="cursor" \
  -f names[]="usage-tracker" -f names[]="token-usage" -f names[]="wsl" \
  -f names[]="tauri" -f names[]="rust" -f names[]="tray" \
  -f names[]="rate-limits" >/dev/null

echo "→ discussions"
gh api -X PATCH "repos/$REPO" -F has_discussions=true >/dev/null

echo "→ vulnerability alerts + automated security fixes"
gh api -X PUT "repos/$REPO/vulnerability-alerts" >/dev/null || true
gh api -X PUT "repos/$REPO/automated-security-fixes" >/dev/null || true

echo "→ ruleset on main"
# Classic branch protection is paid on private repositories; rulesets are not, and they do the
# same job. Admins bypass, so the owner can still merge without a second human.
RULESET=$(cat <<'JSON'
{
  "name": "main",
  "target": "branch",
  "enforcement": "active",
  "conditions": { "ref_name": { "include": ["~DEFAULT_BRANCH"], "exclude": [] } },
  "bypass_actors": [
    { "actor_id": 5, "actor_type": "RepositoryRole", "bypass_mode": "always" },
    { "actor_id": 40727296, "actor_type": "User", "bypass_mode": "always" }
  ],
  "rules": [
    { "type": "deletion" },
    { "type": "non_fast_forward" },
    { "type": "required_linear_history" },
    {
      "type": "required_status_checks",
      "parameters": {
        "strict_required_status_checks_policy": true,
        "required_status_checks": [
          { "context": "Core + CLI (ubuntu-latest)" },
          { "context": "UI type-check" }
        ]
      }
    },
    {
      "type": "pull_request",
      "parameters": {
        "required_approving_review_count": 1,
        "dismiss_stale_reviews_on_push": true,
        "require_code_owner_review": false,
        "require_last_push_approval": false,
        "required_review_thread_resolution": true,
        "allowed_merge_methods": ["squash", "rebase"]
      }
    }
  ]
}
JSON
)

EXISTING=$(gh api "repos/$REPO/rulesets" --jq '.[] | select(.name == "main") | .id' 2>/dev/null || true)
if [ -n "$EXISTING" ]; then
  echo "$RULESET" | gh api -X PUT "repos/$REPO/rulesets/$EXISTING" --input - >/dev/null
  echo "  updated ruleset $EXISTING"
else
  echo "$RULESET" | gh api -X POST "repos/$REPO/rulesets" --input - >/dev/null
  echo "  created ruleset"
fi

echo "✓ done: $REPO"
