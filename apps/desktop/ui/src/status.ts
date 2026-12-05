// The main readout: one card per account with its limit meters, then usage details.
import type { AccountView, LimitView, StatusDocument, UsageSummary } from "./api";
import { h } from "./dom";
import { duration, pct, secondsUntil, tokens, total, usd, weekday } from "./format";

const OPEN_KEY = "tracker.details-open";

function openSet(): Set<string> {
  try {
    return new Set(JSON.parse(localStorage.getItem(OPEN_KEY) ?? "[]") as string[]);
  } catch {
    return new Set();
  }
}

function rememberOpen(id: string, open: boolean) {
  const s = openSet();
  if (open) s.add(id);
  else s.delete(id);
  localStorage.setItem(OPEN_KEY, JSON.stringify([...s]));
}

function meter(l: LimitView): HTMLElement {
  const p = l.projection;
  const reset = secondsUntil(l.resets_at);
  const width = Math.max(0, Math.min(100, l.used_percent));
  const facts: string[] = [];
  if (reset !== null) facts.push(`resets in ${duration(reset)}`);
  if (l.window_seconds && l.window_seconds >= 86_400 && p.window_start) {
    facts.push(`started ${new Date(p.window_start).toLocaleString(undefined, { weekday: "short", hour: "2-digit", minute: "2-digit" })}`);
  }
  if (p.pace !== null) facts.push(`pace ${p.pace.toFixed(1)}×`);
  if (p.projected_percent_at_reset !== null) facts.push(`~${Math.round(Math.min(p.projected_percent_at_reset, 999))}% at reset`);
  if (l.rolled_over) facts.push("new window, no reading yet");

  const warn =
    p.hits_limit_before_reset && p.time_to_limit_secs !== null && l.used_percent < 100
      ? h("p", { class: "burn" }, `At this pace you hit the limit in ${duration(p.time_to_limit_secs)}`)
      : null;

  return h(
    "div",
    { class: `limit level-${p.level}` },
    h("div", { class: "limit-head" }, h("span", { class: "limit-label" }, l.label), h("span", { class: "num limit-pct" }, pct(l.used_percent))),
    h(
      "div",
      {
        class: "bar",
        role: "meter",
        "aria-valuemin": 0,
        "aria-valuemax": 100,
        "aria-valuenow": Math.round(l.used_percent),
        "aria-label": `${l.label} ${pct(l.used_percent)}`,
      },
      h("span", { class: "fill", style: `width:${width}%` }),
    ),
    h("p", { class: "facts" }, facts.join(" · ")),
    warn,
  );
}

function daily(u: UsageSummary): HTMLElement {
  const max = Math.max(1, ...u.daily.map((d) => d.total_tokens));
  return h(
    "div",
    { class: "days", "aria-label": "Tokens per day, last 7 days" },
    ...u.daily.map((d) =>
      h(
        "div",
        { class: "day", title: `${d.date}: ${tokens(d.total_tokens)} tokens · ${usd(d.cost_usd)}` },
        h("span", { class: "day-bar", style: `height:${Math.max(2, (d.total_tokens / max) * 100)}%` }),
        h("span", { class: "day-label" }, weekday(d.date)),
      ),
    ),
  );
}

function row(label: string, value: string, sub?: string): HTMLElement {
  // The third column is always present so values line up across rows.
  return h(
    "div",
    { class: "row" },
    h("span", { class: "row-label" }, label),
    h("span", { class: "num" }, value),
    h("span", { class: "row-sub num" }, sub ?? ""),
  );
}

function details(a: AccountView): HTMLElement | null {
  const u = a.usage;
  if (u.calls_7d === 0) return null;
  const id = `${a.account.id}`;
  const d = h(
    "details",
    { open: openSet().has(id) },
    h("summary", {}, h("span", {}, "Usage"), h("span", { class: "num muted" }, `${tokens(total(u.today))} today · ${usd(u.today_cost_usd)}`)),
    daily(u),
    h(
      "div",
      { class: "rows" },
      row("Today", `${tokens(total(u.today))} tok`, usd(u.today_cost_usd)),
      row("Last 5 hours", `${tokens(total(u.last_5h))} tok`),
      row("Last 7 days", `${tokens(total(u.last_7d))} tok`, usd(u.last_7d_cost_usd)),
    ),
    u.cache_hit_rate_7d !== null
      ? h(
          "div",
          { class: "rows" },
          row(
            "Prompt cache reuse",
            `${Math.round((u.cache_hit_rate_5h ?? u.cache_hit_rate_7d) * 100)}% now`,
            `${Math.round(u.cache_hit_rate_7d * 100)}% 7d`,
          ),
        )
      : null,
    u.by_project.length
      ? h("div", {}, h("h4", {}, "By project (7 days)"), h("div", { class: "rows" }, ...u.by_project.slice(0, 5).map((p) => row(p.project, `${tokens(p.total_tokens)} tok`, usd(p.cost_usd)))))
      : null,
    h("h4", {}, "By model (7 days)"),
    h("div", { class: "rows" }, ...u.by_model.slice(0, 5).map((m) => row(m.model, `${tokens(m.total_tokens)} tok`, m.cost_usd === null ? "n/a" : usd(m.cost_usd)))),
    h(
      "h4",
      {},
      "Token mix (7 days)",
    ),
    h(
      "div",
      { class: "rows" },
      row("Input", tokens(u.last_7d.input)),
      row("Output", tokens(u.last_7d.output)),
      row("Cache write", tokens(u.last_7d.cache_write + u.last_7d.cache_write_1h)),
      row("Cache read", tokens(u.last_7d.cache_read)),
    ),
    a.environments.length > 1
      ? h(
          "div",
          {},
          h("h4", {}, "By environment (7 days)"),
          h(
            "div",
            { class: "rows" },
            ...a.environments.map((e) => row(e.env_label, `${tokens(total(e.usage.last_7d))} tok`, usd(e.usage.last_7d_cost_usd))),
            row("Combined", `${tokens(total(u.last_7d))} tok`, usd(u.last_7d_cost_usd)),
          ),
        )
      : null,
    h("p", { class: "note" }, "Costs are API-equivalent estimates, not your plan's bill."),
  );
  d.addEventListener("toggle", () => rememberOpen(id, d.open));
  return d;
}

function card(a: AccountView): HTMLElement {
  const who = a.account.label ?? (a.credential === "api_key" ? "Local sessions" : "Signed in");
  return h(
    "section",
    { class: `card provider-${a.provider}` },
    h(
      "header",
      { class: "card-head" },
      h("div", {}, h("h3", {}, a.provider_name), h("p", { class: "who" }, who)),
      a.account.plan ? h("span", { class: "plan" }, a.account.plan) : null,
    ),
    h("div", { class: "envs" }, ...a.environments.map((e) => h("span", { class: "chip", title: e.source_dir }, e.env_label))),
    a.limits.length === 0
      ? h("p", { class: "muted small" }, a.credential === "api_key" ? "No plan limit: billed per token by your API provider." : "No limit reading yet.")
      : null,
    ...a.limits.map(meter),
    details(a),
    ...a.warnings.map((w) => h("p", { class: "note" }, w)),
  );
}

export function renderStatus(doc: StatusDocument | null): HTMLElement {
  if (!doc) return h("div", { class: "empty" }, h("p", {}, "Reading usage…"));
  if (doc.accounts.length === 0) {
    return h(
      "div",
      { class: "empty" },
      h("h3", {}, "No sign-ins found"),
      h("p", { class: "muted" }, "Sign in to Claude Code, Codex or Cursor on this machine (or inside WSL) and the readout appears here."),
    );
  }
  const list = h("div", { class: "cards" }, ...doc.accounts.map(card));
  if (doc.accounts.length > 1) {
    list.append(
      h(
        "p",
        { class: "totals num muted" },
        `All accounts · today ${tokens(doc.totals.today_tokens)} tok ${usd(doc.totals.today_cost_usd)} · 7d ${tokens(doc.totals.last_7d_tokens)} tok ${usd(doc.totals.last_7d_cost_usd)}`,
      ),
    );
  }
  for (const e of doc.errors) list.append(h("p", { class: "note" }, e));
  return list;
}
