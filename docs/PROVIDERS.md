# Providers: exactly what is read

Tracker reads files that the AI tools already keep on your machine. It never writes to them,
never refreshes tokens, and never stores prompts, code, outputs or file paths from logs. Run
`tracker sources` to see every directory it would read on your machine.

Paths below use `~` for the home directory of each environment: your Windows profile
(`C:\Users\you`), your Linux home, and on Windows each running WSL distro's home seen as
`\\wsl.localhost\<distro>\home\<user>`.

Network access for usage is **off by default** for tools that keep readings on disk. It happens
only if you turn on *Live refresh* for a tool, and then only to that tool's own endpoint, using
the token that tool already stored. For the key-based plans (z.ai, Kimi Code) the call is the
only source, so it is on as soon as you add a key.

---

## Claude Code (`crates/core/src/provider/claude.rs`)

**Accounts.** One per config directory:
* `~/.claude` (default; `~/.config/claude` when only that exists),
* `~/.claude-*` siblings that contain `.credentials.json`,
* `$CLAUDE_CONFIG_DIR` (native environment only; may list several dirs),
* `claude.extra_dirs` in `~/.tracker/config.json`.

**Files and keys read**

| File | Keys | Used for |
|---|---|---|
| `~/.claude.json` (default dir) or `<dir>/.claude.json` | `oauthAccount.accountUuid`, `oauthAccount.emailAddress` | account id (hashed) and label |
| same | `cachedUsageUtilization.{fetchedAtMs, accountUuid, utilization}` | limits: `five_hour`, `seven_day`, `seven_day_opus`, `seven_day_sonnet`, … (`utilization` in %, `resets_at`) |
| `<dir>/.credentials.json` | `claudeAiOauth.{subscriptionType, rateLimitTier, expiresAt}` | plan name, token expiry |
| same | `claudeAiOauth.accessToken` | **only** with live refresh on |
| `<dir>/projects/**/*.jsonl` and `~/.config/claude/projects/**/*.jsonl` (files modified in the last 8 days) | lines with `"type":"assistant"`: `timestamp`, `requestId`, `message.id`, `message.model`, `message.usage.{input_tokens, output_tokens, cache_creation_input_tokens, cache_read_input_tokens, cache_creation.ephemeral_5m_input_tokens, cache_creation.ephemeral_1h_input_tokens, output_tokens_details.thinking_tokens}`, and the last folder name of `cwd` | tokens per model, per project and per day; cost estimate; prompt-cache reuse |

Not read: `message.content`, user lines, tool calls/results, the full `cwd` path (only its last folder name is kept), `gitBranch`, MCP tokens in
`.credentials.json` (`mcpOAuth`), `history.jsonl`, anything else in `~/.claude.json`.

Duplicate log lines (Claude Code writes one line per content block with the same usage) are
de-duplicated by `message.id` + `requestId`. The cached limit reading is ignored if its
`accountUuid` differs from the signed-in account.

**Live refresh (opt-in)**
`GET https://api.anthropic.com/api/oauth/usage` with `Authorization: Bearer <accessToken>` and
`anthropic-beta: oauth-2025-04-20`. Same response shape as `cachedUsageUtilization.utilization`.
At most once per `live_min_interval_secs` (default 5 min) per account. Skipped when the token is
expired.

---

## Codex (`crates/core/src/provider/codex.rs`)

**Accounts.** One per Codex home: `$CODEX_HOME` (native only), `~/.codex`, `~/.codex-*` siblings
with `auth.json`, `codex.extra_dirs`.

**Files and keys read**

| File | Keys | Used for |
|---|---|---|
| `<dir>/auth.json` | `tokens.account_id`; claims of `tokens.id_token`: `email`, `https://api.openai.com/auth.chatgpt_plan_type`, `…chatgpt_account_id`; `exp` claim of `tokens.access_token`; presence of `OPENAI_API_KEY` / `auth_mode` | account id (hashed), label, plan, token expiry, API-key logins |
| same | `tokens.access_token` | **only** with live refresh on |
| `<dir>/sessions/YYYY/MM/DD/rollout-*.jsonl`, `<dir>/archived_sessions/*.jsonl` (modified in the last 8 days) | `event_msg` lines with `payload.type == "token_count"`: `timestamp`, `payload.info.last_token_usage.*`, `payload.info.total_token_usage.total_tokens`, `payload.rate_limits.{primary, secondary}.{used_percent, window_minutes, resets_at \| resets_in_seconds}`; `turn_context` lines: `payload.model` | tokens per model per day; limits from the newest `rate_limits` snapshot |

Not read: `session_meta` (instructions, cwd, git), `response_item` (prompts, outputs, tool calls),
`history.jsonl`, the SQLite state files, `config.toml`.

Windows: `window_minutes` 300 → 5-hour session, 10080 → weekly, ≥40000 → monthly (free plan),
anything else → "N-hour window". Input tokens are reported including cached ones; we split
`input − cached_input` (uncached) and `cached_input` (cache read).

**Live refresh (opt-in)**
`GET https://chatgpt.com/backend-api/wham/usage` with `Authorization: Bearer <access_token>` and
`ChatGPT-Account-Id: <account_id>`. Parsed fields: `rate_limit.primary_window` /
`secondary_window` → `used_percent`, `limit_window_seconds`, `reset_at` or `reset_after_seconds`.
This endpoint is not a documented public API; if it changes, Tracker falls back to the session-log
reading and shows a note.

---

## Cursor (`crates/core/src/provider/cursor.rs`)

**Accounts.** The signed-in Cursor user on the native OS. Cursor runs on the host even when you
edit inside WSL, so WSL environments are not scanned for Cursor.

**Files and keys read** (SQLite, opened read-only)

| OS | File |
|---|---|
| Windows | `%APPDATA%\Cursor\User\globalStorage\state.vscdb` |
| Linux | `~/.config/Cursor/User/globalStorage/state.vscdb` |

Table `ItemTable`, keys `cursorAuth/accessToken` (JWT `sub` and `exp` claims; token used only
with live refresh), `cursorAuth/cachedEmail`, `cursorAuth/stripeMembershipType`. No other keys
(editor history, workspace state, …) are queried.

Cursor stores no usage numbers locally, so **limits require live refresh**:
* `GET https://cursor.com/api/usage-summary`: `billingCycleStart`, `billingCycleEnd`,
  `individualUsage.plan.{used, limit}`, `individualUsage.onDemand.{enabled, used, limit}`.
* Fallback `GET https://cursor.com/api/usage?user=<user id>`: `gpt-4.{numRequests,
  maxRequestUsage}`, `startOfMonth` (older request-based plans).

Both requests send the cookie `WorkosCursorSessionToken=<user id>%3A%3A<access token>`, built
from the local sign-in. No browser cookies are read or pasted. These endpoints are what Cursor's
own dashboard uses and are not a documented API; responses are parsed defensively.

---

## GitHub Copilot (`crates/core/src/provider/copilot.rs`)

**Account.** The GitHub login of the Copilot editor plugins on the native OS.

| OS | File |
|---|---|
| Windows | `%LOCALAPPDATA%\github-copilot\apps.json` / `hosts.json` |
| Linux | `~/.config/github-copilot/apps.json` / `hosts.json` |

Only the `github.com` entry's `user` and `oauth_token` are used. Copilot keeps no usage on disk,
so limits need live refresh: `GET https://api.github.com/copilot_internal/user` (the endpoint the
editors' quota panel uses; headers `Authorization: token …`, `Editor-Version`,
`Editor-Plugin-Version`, `X-Github-Api-Version`). Parsed: `copilot_plan`, `quota_reset_date`,
`quota_snapshots.{premium_interactions, chat, completions}.{percent_remaining, entitlement,
remaining, unlimited}`. Unlimited snapshots are hidden. Premium requests reset on the 1st of the
month (UTC). Undocumented endpoint; parsed defensively.

## Gemini CLI and Qwen Code (`crates/core/src/provider/gemini.rs`)

**Account.** `~/.gemini/oauth_creds.json` (`~/.qwen/oauth_creds.json`): `id_token` claims
(`sub`, `email`) and `expiry_date`; `access_token` only for live refresh (Gemini only).

**Usage.** Recorded sessions `~/.gemini/tmp/<project hash>/chats/*.json` (Qwen: `~/.qwen/tmp/...`),
in every environment including WSL. Per message only `id`, `type`, `timestamp`, `model` and
`tokens.{input, output, cached, thoughts, tool}`; message content is skipped.

**Live refresh (Gemini, opt-in).** `POST https://cloudcode-pa.googleapis.com/v1internal:loadCodeAssist`
(project), then `POST https://cloudcode-pa.googleapis.com/v1internal:retrieveUserQuota`
(`buckets[].{remainingFraction, resetTime, modelId}`). Google stopped serving CLI quota to
personal accounts in 2026; Workspace and Code Assist Standard/Enterprise accounts still work.

## OpenCode (`crates/core/src/provider/opencode.rs`)

`~/.local/share/opencode/storage/message/<session>/<message>.json` in every environment.
Only assistant messages' `id`, `sessionID`, `modelID`, `time.created`, `tokens` and the last
folder of `path.cwd`. OpenCode uses your own API keys, so there is no plan limit to show; the
readout is tokens, cost and projects.

## z.ai GLM Coding Plan and Kimi Code (`crates/core/src/provider/keyed.rs`)

These vendors expose usage only through an API-key endpoint. The key comes from an environment
variable (`Z_AI_API_KEY` / `ZAI_API_KEY`, `KIMI_CODE_API_KEY`) or from the key you paste in
Settings (saved in `~/.tracker/config.json`). No other files are read.

* z.ai: `GET https://api.z.ai/api/monitor/usage/quota/limit` → `data.planName`,
  `data.limits[].{type, percentage, usage, currentValue, remaining, nextResetTime}`.
* Kimi Code: `GET https://api.kimi.com/coding/v1/usages` → `usage.{limit, used, resetTime}`
  (weekly) and `limits[].{window.{duration, timeUnit}, detail.{limit, used, resetTime}}` (5-hour).

## OpenRouter (`crates/core/src/provider/keyed.rs`)

OpenRouter bills per token, so it reports a balance and a spend, not a percentage. The key comes
from `OPENROUTER_API_KEY` or from the key you paste in Settings. Both endpoints are tried and
merged; a 401 from the one your key type cannot use is expected and is not reported as an error.

* Management key: `GET https://openrouter.ai/api/v1/credits` → `data.{total_credits, total_usage}`
  → a "Credits" balance of `total_credits - total_usage`.
* Any key: `GET https://openrouter.ai/api/v1/key` → `data.{label, usage, limit, limit_remaining,
  is_free_tier}` → "Key spend" of `usage` against `limit` when the key has one, and the key's
  label as the plan.
* Nothing else is read: no prompts, no per-model history. Spend history comes from the request
  logs of the tools that call OpenRouter, priced like any other provider.

## What Tracker writes

Only inside `~/.tracker` (or `$TRACKER_HOME`):

| File | Content |
|---|---|
| `status.json` | the agent-readable status (`docs/STATUS_JSON.md`) |
| `config.json` | settings |
| `history.json` | limit percentages + timestamps (8 days), for burn rates |
| `alert-state.json` | which alerts already fired, last 20 alerts |

## Adding a provider

1. Add a variant to `ProviderId` and a `ProviderSettings` field in `Config`.
2. Create `crates/core/src/provider/<name>.rs` implementing `Provider` (`discover` = cheap stat
   calls, `read` = one account).
3. Register it in `provider::registry()`.
4. Add fixtures under `crates/core/tests/fixtures/<name>/` and tests next to the parser.
5. Document the files and endpoints here.

## Cline, Roo Code and Kilo Code (`crates/core/src/provider/vscode.rs`)

VS Code extensions that use your own API keys, so there is no plan limit.

* Found under `<config>/<Editor>/User/globalStorage/<extension>/tasks/<task>/` for the editors
  `Code`, `Code - Insiders`, `VSCodium`, `Cursor` and `Windsurf` (`%APPDATA%` on Windows,
  `~/.config` on Linux, also inside WSL). Extension ids: `saoudrizwan.claude-dev` (Cline),
  `rooveterinaryinc.roo-cline` (Roo Code), `kilocode.kilo-code` (Kilo Code).
* `ui_messages.json`: each `say: "api_req_started"` message's `text` is JSON with `tokensIn`,
  `tokensOut`, `cacheWrites`, `cacheReads` and `cost`. Only those numbers are read; the request
  text is never kept.
* The cost the extension reports is used as is (`UsageEvent.cost_usd`) instead of our price
  table, because these tools talk to any provider at that provider's price.
* Cline's `task_metadata.json` `model_usage[]` names the model; Roo and Kilo show "unknown".
* Each editor is its own account line ("Cline in Cursor").

## Continue (`crates/core/src/provider/continue_dev.rs`)

Open-source assistant for VS Code and JetBrains, using your own API keys (no plan limit).

* `~/.continue/dev_data/0.2.0/tokensGenerated.jsonl` (also `0.1.0/`), written by default
  (`DEFAULT_DEV_DATA_LEVEL = "all"`, `LOCAL_DEV_DATA_VERSION = "0.2.0"` in `core/data/log.ts`).
* Per line: `timestamp`, `model`, `provider`, `promptTokens`, `generatedTokens`
  (`packages/config-yaml/src/schemas/data/tokensGenerated`). No cache counts are logged.
* Cost comes from our price table by model name.

## Crush (`crates/core/src/provider/crush.rs`)

Charm's terminal agent, using your own API keys (no plan limit). Checked against
charmbracelet/crush `internal/projects/projects.go`, `internal/config/load.go`
(`GlobalConfigData`) and `internal/db/migrations`.

* `projects.json` in `~/.local/share/crush/` (Windows `%LOCALAPPDATA%\crush\`) lists each
  project's `data_dir`; each holds `crush.db` (SQLite, opened read-only).
* `sessions.prompt_tokens`, `completion_tokens`, `cost`, `updated_at`: running totals per
  session, counted at the session's last update. Model from the latest assistant message's
  `model` column. Message `parts` (the conversation) are never read.
* Windows paths in `projects.json` are mapped to `/mnt/<drive>/` when read from WSL.

## Goose (`crates/core/src/provider/goose.rs`)

Open-source agent (CLI and desktop), your own API keys (no plan limit). Checked against
aaif-goose/goose `documentation/docs/guides/logs.md` and
`crates/goose/src/session/session_manager.rs`.

* `~/.local/share/goose/sessions/sessions.db`; Windows `%APPDATA%\Block\goose\data\sessions\sessions.db`.
* `sessions.accumulated_{input,output,cache_read,cache_write}_tokens`, `accumulated_cost`,
  `updated_at`, `working_dir`, `model_config_json.model_name`. Columns missing in older
  databases fall back (`input_tokens`/`output_tokens`) or are skipped.
* Goose's input count includes cached input (`token_usage.rs`: cache read/write "are subsets
  of this"), so input is stored as input minus cache read and write.
* Totals per session, counted at the last update. Messages are never read.
