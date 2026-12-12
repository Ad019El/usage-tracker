// Entry point for every window. `?view=panel` is the flyout/panel, `?view=mini` the
// always-on-top mini readout.
import "./styles.css";
import { api, type AppInfo, type Config, type Platform, type StatusDocument } from "./api";
import { gauge, h } from "./dom";
import { clock, duration, pct, secondsUntil } from "./format";
import { renderSettings } from "./settings";
import { shareCard } from "./share";
import { renderStatus } from "./status";

const view = new URLSearchParams(location.search).get("view") ?? "panel";
const root = document.getElementById("app")!;

let status: StatusDocument | null = null;
let config: Config | null = null;
let platform: Platform | null = null;
let info: AppInfo | null = null;
let page: "status" | "settings" = "status";
/** Transient message under the header (share result, clipboard fallback). */
let notice: string | null = null;

function applyTheme() {
  document.documentElement.dataset.theme = config?.theme ?? "system";
  document.documentElement.dataset.os = platform?.os ?? "linux";
  document.documentElement.dataset.view = view;
  document.documentElement.dataset.privacy = config?.privacy_mode ? "on" : "off";
}

function header(): HTMLElement {
  const back = page === "settings" ? h("button", { class: "icon-btn", title: "Back", "aria-label": "Back", onclick: () => go("status") }, "←") : null;
  return h(
    "header",
    { class: "top", "data-tauri-drag-region": platform?.flyout ? undefined : true },
    back,
    h("span", { class: "brand" }, gauge(16), h("span", {}, page === "settings" ? "Settings" : (info?.name ?? "Tracker"))),
    h(
      "div",
      { class: "actions" },
      page === "status" ? h("button", { class: "icon-btn", title: "Refresh now", "aria-label": "Refresh now", onclick: () => api.refresh() }, "⟳") : null,
      page === "status" ? h("button", { class: "icon-btn", title: "Settings", "aria-label": "Settings", onclick: () => go("settings") }, "⚙") : null,
    ),
  );
}

function footer(): HTMLElement {
  const updated = status ? `Updated ${clock(status.generated_at)}` : "";
  const shortcut = platform?.shortcut_registered ? ` · ${platform.shortcut_label}` : "";
  return h(
    "footer",
    { class: "bottom" },
    h("span", { class: "muted small" }, updated + shortcut),
    h("button", { class: "link small", onclick: () => api.quit() }, "Quit"),
  );
}

function renderPanel() {
  const body =
    page === "settings" && config && platform && info
      ? renderSettings({
          config,
          platform,
          info,
          onChange: async (c) => {
            config = await api.setConfig(c);
            applyTheme();
            return config;
          },
        })
      : renderStatus(status, {
          planPrices: config?.plan_prices ?? {},
          showLabels: config?.show_account_labels ?? true,
          notice,
          onPlanPrice: async (key, value) => {
            if (!config) return;
            const prices = { ...config.plan_prices };
            if (value > 0) prices[key] = value;
            else delete prices[key];
            config = await api.setConfig({ ...config, plan_prices: prices });
            render();
          },
          onShare: (account) => {
            if (!status) return;
            shareCard(account, status, Boolean(config?.show_account_labels && !config?.privacy_mode))
              .then((m) => {
                notice = m;
                render();
              })
              .catch((e) => {
                notice = `Could not share: ${String(e)}`;
                render();
              });
            setTimeout(() => {
              if (notice) {
                notice = null;
                if (page === "status") render();
              }
            }, 4000);
          },
        });
  const shell = h("div", { class: "shell" }, header(), h("main", { class: "scroll" }, body), footer());
  root.replaceChildren(shell);
}

function renderMini() {
  const rows =
    status
      ? status.accounts.map((a) => {
          const l = a.limits.reduce<(typeof a.limits)[number] | null>((m, x) => (!m || x.used_percent > m.used_percent ? x : m), null);
          return h(
            "div",
            { class: `mini-row level-${l?.projection.level ?? "ok"}` },
            h("span", { class: "mini-name" }, a.provider_name),
            h("span", { class: "num mini-pct" }, l ? pct(l.used_percent) : "–"),
            h("span", { class: "num muted" }, l ? duration(secondsUntil(l.resets_at)) : ""),
          );
        })
      : [h("div", { class: "mini-row" }, h("span", { class: "mini-name" }, "Reading…"))];
  root.replaceChildren(h("div", { class: "mini", "data-tauri-drag-region": true, ondblclick: () => api.showPanel() }, ...rows));
}

function render() {
  if (view === "mini") renderMini();
  else renderPanel();
}

function go(p: "status" | "settings") {
  page = p;
  render();
  root.querySelector(".scroll")?.scrollTo({ top: 0 });
}

async function init() {
  [config, platform, info, status] = await Promise.all([api.config(), api.platform(), api.appInfo(), api.status()]);
  applyTheme();
  render();
  await api.onStatus((s) => {
    status = s;
    // Don't re-render settings under the user's cursor; status view only.
    if (page === "status" || view === "mini") render();
  });
  await api.onNavigate((p) => go(p === "settings" ? "settings" : "status"));
  // Keep countdowns fresh between refreshes.
  setInterval(() => {
    if (page === "status" || view === "mini") render();
  }, 30_000);
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && platform?.flyout) void api.hide();
  });
}

init().catch((e) => {
  root.replaceChildren(h("p", { class: "note" }, `Could not start: ${String(e)}`));
});
