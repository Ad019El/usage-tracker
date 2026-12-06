// Types mirror tracker-core's StatusDocument / Config (docs/STATUS_JSON.md) and wrappers for
// the app's commands. The UI has no other access to the system.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type ProviderId = "claude" | "codex" | "cursor" | "copilot" | "gemini" | "qwen" | "opencode" | "openrouter" | "zai" | "kimi" | "cline" | "roo" | "kilo" | "continue" | "crush" | "goose";
export type Level = "ok" | "warn" | "critical";

export interface TokenTotals {
  input: number;
  output: number;
  cache_write: number;
  cache_write_1h: number;
  cache_read: number;
  reasoning: number;
}

export interface Projection {
  level: Level;
  seconds_to_reset: number | null;
  window_start: string | null;
  elapsed_fraction: number | null;
  pace: number | null;
  burn_rate_per_hour: number | null;
  burn_rate_recent: boolean;
  projected_percent_at_reset: number | null;
  time_to_limit_secs: number | null;
  hits_limit_before_reset: boolean;
}

export interface LimitView {
  key: string;
  label: string;
  scope: "session" | "weekly" | "weekly_model" | "monthly" | "other";
  model?: string;
  used_percent: number;
  resets_at: string | null;
  window_seconds: number | null;
  source: "live" | "vendor_cache" | "session_log";
  observed_at: string;
  rolled_over: boolean;
  projection: Projection;
}

export type MetricUnit = "usd" | "credits" | "requests" | "tokens";

/** A credit balance or a spend total: no percentage, so it never drives the tray. */
export interface Balance {
  key: string;
  label: string;
  kind: "available" | "spent";
  unit: MetricUnit;
  amount: number;
  limit?: number;
  resets_at?: string | null;
  source: LimitView["source"];
  observed_at: string;
}

export interface ProjectUsage {
  project: string;
  total_tokens: number;
  cost_usd: number;
}

export interface UsageSummary {
  today: TokenTotals;
  today_cost_usd: number;
  last_5h: TokenTotals;
  last_5h_cost_usd: number;
  last_7d: TokenTotals;
  last_7d_cost_usd: number;
  unpriced_tokens_7d: number;
  calls_7d: number;
  by_model: { model: string; tokens: TokenTotals; total_tokens: number; cost_usd: number | null }[];
  daily: { date: string; total_tokens: number; cost_usd: number }[];
  by_project: ProjectUsage[];
  cache_hit_rate_5h: number | null;
  cache_hit_rate_7d: number | null;
}

export interface AccountView {
  provider: ProviderId;
  provider_name: string;
  account: { id: string; label: string | null; plan: string | null; identity_known: boolean };
  credential: "present" | "expired" | "missing" | "api_key";
  environments: { env_id: string; env_label: string; source_dir: string; usage: UsageSummary }[];
  limits: LimitView[];
  balances: Balance[];
  usage: UsageSummary;
  warnings: string[];
  plan_price_usd?: number | null;
  plan_value_multiple?: number | null;
}

export interface StatusDocument {
  schema_version: number;
  generated_at: string;
  app: { name: string; version: string };
  environments: { id: string; label: string }[];
  accounts: AccountView[];
  totals: { today_tokens: number; today_cost_usd: number; last_7d_tokens: number; last_7d_cost_usd: number };
  highest: { provider: ProviderId; used_percent: number; level: Level } | null;
  recent_alerts: { title: string; body: string; at: string }[];
  errors: string[];
}

export interface ProviderSettings {
  enabled: boolean;
  live_refresh: boolean;
  extra_dirs: string[];
  api_key?: string | null;
}

export type Theme = "system" | "light" | "dark";
export type TrayDisplay = "highest_percent" | "ring" | "session_percent" | "weekly_percent" | "logo_only";
export type TrayWindow = "any" | "session" | "weekly" | "monthly";
export type TrayValue = "used_percent" | "left_percent" | "reset_in" | "cost_today";
export type TrayStyle = "number" | "ring" | "ring_number" | "logo";
export type TrayColor = "level" | "mono";
export interface TrayIconSettings {
  tool: ProviderId | null;
  window: TrayWindow;
  value: TrayValue;
  style: TrayStyle;
  color: TrayColor;
}
export interface TrayPreview {
  size: number;
  rgba: number[];
  tooltip: string;
}

export interface Config {
  refresh_interval_secs: number;
  live_min_interval_secs: number;
  claude: ProviderSettings;
  codex: ProviderSettings;
  cursor: ProviderSettings;
  copilot: ProviderSettings;
  gemini: ProviderSettings;
  qwen: ProviderSettings;
  opencode: ProviderSettings;
  openrouter: ProviderSettings;
  zai: ProviderSettings;
  kimi: ProviderSettings;
  cline: ProviderSettings;
  roo: ProviderSettings;
  kilo: ProviderSettings;
  continue: ProviderSettings;
  crush: ProviderSettings;
  goose: ProviderSettings;
  wsl: { enabled: boolean; include_stopped: boolean; exclude: string[] };
  include_windows_host: boolean;
  alerts: {
    enabled: boolean;
    thresholds: number[];
    on_reset: boolean;
    burn_rate_minutes: number;
    use_it_or_lose_it: boolean;
    sound: boolean;
  };
  guard: {
    enabled: boolean;
    warn_session_usd: number;
    stop_session_usd: number;
    stop_session_percent: number;
    stop_weekly_percent: number;
  };
  autostart: boolean;
  theme: Theme;
  tray_display: TrayDisplay;
  tray_icons: TrayIconSettings[];
  write_status_json: boolean;
  show_account_labels: boolean;
  hidden_accounts: string[];
  privacy_mode: boolean;
  plan_prices: Record<string, number>;
  check_updates: boolean;
}

export interface Platform {
  os: "windows" | "linux" | "macos";
  wayland: boolean;
  desktop: string | null;
  tray_click_events: boolean;
  flyout: boolean;
  shortcut_registered: boolean;
  shortcut_label: string;
  updater_compiled_in: boolean;
  /** Built for the Microsoft Store package (start at login via the package's startup task). */
  store_build: boolean;
  /** Store build: why "Start at login" cannot follow the toggle. */
  autostart_note: string | null;
}

export interface AppInfo {
  name: string;
  version: string;
  domain: string;
  support_email: string;
  data_dir: string;
}

export const api = {
  status: () => invoke<StatusDocument | null>("get_status"),
  refresh: () => invoke<void>("refresh_now"),
  config: () => invoke<Config>("get_config"),
  setConfig: (config: Config) => invoke<Config>("set_config", { config }),
  platform: () => invoke<Platform>("get_platform"),
  appInfo: () => invoke<AppInfo>("app_info"),
  open: (url: string) => invoke<void>("open_external", { url }),
  hide: () => invoke<void>("hide_window"),
  showPanel: () => invoke<void>("show_panel"),
  openSettings: () => invoke<void>("open_settings"),
  quit: () => invoke<void>("quit"),
  trayPreview: (icon: TrayIconSettings) => invoke<TrayPreview>("tray_preview", { icon }),
  onStatus: (cb: (s: StatusDocument) => void): Promise<UnlistenFn> =>
    listen<StatusDocument>("status", (e) => cb(e.payload)),
  onNavigate: (cb: (view: string) => void): Promise<UnlistenFn> => listen<string>("navigate", (e) => cb(e.payload)),
};
