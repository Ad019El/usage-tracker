# `status.json` (schema v2)

The desktop app rewrites `~/.tracker/status.json` atomically on every refresh (or `$TRACKER_HOME/status.json`).
`tracker status --json` prints the same document from a fresh scan; `tracker status --json --cached` reads the file.
Adding fields is not breaking; removing or renaming fields bumps `schema_version`.

## Top level

| Field | Type | Notes |
|---|---|---|
| `schema_version` | int | `2` |
| `generated_at` | RFC 3339 | |
| `app` | `{name, version}` | |
| `environments` | `[{id, label, kind: {type: native\|wsl\|windows_host, …}, os, home}]` | scanned places |
| `accounts` | `[AccountView]` | one per vendor account, merged across environments |
| `totals` | `{by_provider: [...], today_tokens, today_cost_usd, last_7d_tokens, last_7d_cost_usd}` | combined across all accounts |
| `highest` | `{provider, account_id, account_label, limit_key, limit_label, used_percent, level, resets_at}` or `null` | what the tray icon shows |
| `recent_alerts` | `[{kind, account_id, limit_key, title, body, at}]` | last 20 |
| `errors` | `[string]` | non-fatal problems |

## AccountView

`provider` (`claude|codex|cursor|openrouter|…`), `provider_name`, `account {id, label, plan, identity_known}`,
`credential` (`present|expired|missing|api_key`), `environments [{env_id, env_label, source_dir, credential, usage}]`,
`limits [Limit]`, `balances [Balance]`, `usage` (combined, de-duplicated), `warnings [string]`,
`plan_price_usd?` and `plan_value_multiple?` (see below).

**Limit**: `key` (`five_hour`, `seven_day`, `seven_day_opus`, `monthly`, …), `label`, `scope`
(`session|weekly|weekly_model|monthly|other`), `model?`, `used_percent`, `resets_at`, `window_seconds`,
`source` (`live|vendor_cache|session_log`), `observed_at`, `rolled_over`, and
`projection {level (ok|warn|critical), seconds_to_reset, elapsed_fraction, pace, burn_rate_per_hour, burn_rate_recent, projected_percent_at_reset, time_to_limit_secs, hits_limit_before_reset}`.

**Balance**: `key`, `label`, `kind` (`available|spent`), `unit` (`usd|credits|requests|tokens`),
`amount` (what is left for `available`, what was used for `spent`), `limit?` (starting amount or
cap), `resets_at?`, `source`, `observed_at`. Balances are never percentages: they do not drive the
tray icon, thresholds or projections.

**Plan value**: `plan_price_usd` is what the user entered as the plan's monthly price.
`plan_value_multiple` is `last_7d_cost_usd` divided by a week of that price (`price × 7 / 30.44`):
2.0 means the week's usage was worth twice what the plan costs for a week. Both are omitted until a
price is set.

**Usage**: `today`, `last_5h`, `last_7d` (token totals `{input, output, cache_write, cache_write_1h, cache_read, reasoning}`),
`today_cost_usd`, `last_5h_cost_usd`, `last_7d_cost_usd` (API-equivalent estimates), `unpriced_tokens_7d`, `calls_7d`,
`by_model [{model, tokens, total_tokens, cost_usd}]`, `daily [{date, total_tokens, cost_usd}]` (7 entries, oldest first, local dates).

## Example (abridged)

```json
{
  "schema_version": 2,
  "generated_at": "2026-11-28T10:00:00Z",
  "app": { "name": "Tracker", "version": "0.1.0" },
  "accounts": [{
    "provider": "claude", "provider_name": "Claude Code",
    "account": { "id": "claude:a5b2d3eccaa7", "label": "dev@example.com", "plan": "max 5x", "identity_known": true },
    "credential": "present",
    "environments": [
      { "env_id": "windows", "env_label": "Windows", "source_dir": "C:\\Users\\dev\\.claude", "credential": "present", "usage": { "…": "…" } },
      { "env_id": "wsl:Ubuntu:dev", "env_label": "WSL · Ubuntu", "source_dir": "\\\\wsl.localhost\\Ubuntu\\home\\dev\\.claude", "credential": "present", "usage": { "…": "…" } }
    ],
    "limits": [{
      "key": "five_hour", "label": "5-hour session", "scope": "session",
      "used_percent": 72, "resets_at": "2026-11-28T12:00:00Z", "window_seconds": 18000,
      "source": "vendor_cache", "observed_at": "2026-11-28T09:58:00Z", "rolled_over": false,
      "projection": { "level": "warn", "seconds_to_reset": 7200, "elapsed_fraction": 0.6, "pace": 1.2,
        "burn_rate_per_hour": 24, "burn_rate_recent": true, "projected_percent_at_reset": 120,
        "time_to_limit_secs": 4200, "hits_limit_before_reset": true }
    }],
    "usage": { "today_cost_usd": 9.28, "last_7d_cost_usd": 59.35, "calls_7d": 812, "…": "…" },
    "balances": [{
      "key": "key_spend", "label": "Key spend", "kind": "spent", "unit": "usd",
      "amount": 3.5, "limit": 10, "source": "live", "observed_at": "2026-11-28T09:58:00Z"
    }],
    "plan_price_usd": 20, "plan_value_multiple": 1.8,
    "warnings": []
  }],
  "highest": { "provider": "claude", "limit_key": "five_hour", "used_percent": 72, "level": "warn", "…": "…" },
  "recent_alerts": [], "errors": []
}
```

## Consumers

Shell prompt / tmux:

```sh
tracker status --line --cached          # "claude 72% · codex 23%"
jq -r '.highest.used_percent // empty' ~/.tracker/status.json
```

tmux: `set -g status-right '#(tracker status --line --cached)'`

Claude Code status line and guard: `tracker statusline install` and `tracker guard install` write
these (with a backup), or add them by hand:

```json
{
  "statusLine": { "type": "command", "command": "tracker status --line --cached" },
  "hooks": {
    "PreToolUse": [{
      "matcher": "Bash|Edit|Write|MultiEdit|NotebookEdit",
      "hooks": [{ "type": "command", "command": "tracker guard check" }]
    }]
  }
}
```

`tracker guard check` exits 2 (blocking the tool call, with stderr as the reason) at the caps under
`"guard"` in `~/.tracker/config.json`, and ignores a `status.json` older than 10 minutes.

### Waybar module

`~/.config/waybar/config`:

```json
"custom/tracker": {
  "exec": "tracker waybar --cached",
  "return-type": "json",
  "interval": 30,
  "format": "◯ {}",
  "on-click": "tracker-desktop --toggle"
}
```

`~/.config/waybar/style.css`:

```css
#custom-tracker.ok { color: #4ade80; }
#custom-tracker.warn { color: #f5b400; }
#custom-tracker.critical { color: #f87171; }
#custom-tracker.locked, #custom-tracker.empty { color: #a39a8a; }
```

Without the desktop app (e.g. a tiling WM with no tray), run `tracker watch` as a user service to keep
`status.json` fresh, or drop `--cached` to scan on each poll (~0.2 s).
