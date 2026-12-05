#!/usr/bin/env bash
# Apply the GitHub settings a public, contribution-friendly Tracker needs.
#
# Branch protection is only free on a PUBLIC repository. On a private repository without GitHub Pro
# the protection call fails with "Upgrade to GitHub Pro or make this repository public".
#
# Usage: ./scripts/repo-settings.sh [owner/repo]     (default: getquietbuilds/usage-tracker)
set -euo pipefail

REPO="${1:-getquietbuilds/usage-tracker}"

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

echo "→ branch protection on main"
# enforce_admins=false so the owner can still push and merge without a second human.
# 1 approval is required from everyone else once the repository is public.
#
# No required status checks: CI runs on pushes to main, not on pull requests, so a required
# check would never report and every PR would be blocked. Add them back together with the
# pull_request trigger in .github/workflows/ci.yml when this repository is public (Actions
# minutes are free there).
gh api -X PUT "repos/$REPO/branches/main/protection" \
  -F "enforce_admins=false" \
  -F "required_pull_request_reviews[required_approving_review_count]=1" \
  -F "required_pull_request_reviews[dismiss_stale_reviews]=true" \
  -F "required_pull_request_reviews[require_last_push_approval]=false" \
  -F "restrictions=" \
  -F "required_linear_history=true" \
  -F "allow_force_pushes=false" \
  -F "allow_deletions=false" \
  -F "block_creations=false" \
  -F "required_conversation_resolution=true" >/dev/null

echo "✓ done: $REPO"
