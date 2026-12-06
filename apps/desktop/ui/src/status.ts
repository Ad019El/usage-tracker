// The main readout: what needs you, then one card per account with its meters, balances and
// usage details.
import type { AccountView, Balance, LimitView, StatusDocument, UsageSummary } from "./api";
import { h } from "./dom";
import { amount, duration, pct, secondsUntil, tokens, total, usd, weekday } from "./format";

const OPEN_KEY = "tracker.details-open";

export type StatusOptions = {
  /** account id or provider -> monthly plan price in USD */
  planPrices: Record<string, number>;
  onPlanPrice: (key: string, usd: number) => void;
  showLabels: boolean;
  onShare: (account: AccountView) => void;
  notice: string | null;
};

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
    { class: `limit level-${p.level}`, "data-limit": `${l.key}` },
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
      // Where an even pace would be now: the tick moves with the clock.
      p.elapsed_fraction !== null && p.elapsed_fraction > 0.01 && p.elapsed_fraction < 0.99
        ? h("span", { class: "pace-tick", style: `left:${p.elapsed_fraction * 100}%`, title: "Even pace by now" })
        : null,
    ),
    h("p", { class: "facts" }, facts.join(" · ")),
    warn,
  );
}

function balance(b: Balance): HTMLElement {
  const cap = b.limit === undefined || b.limit === null ? null : amount(b.limit, b.unit);
  const text =
    b.kind === "available"
      ? cap
        ? `${amount(b.amount, b.unit)} left of ${cap}`
        : `${amount(b.amount, b.unit)} left`
      : cap
        ? `${amount(b.amount, b.unit)} of ${cap} used`
        : `${amount(b.amount, b.unit)} used`;
  const filled = b.kind === "spent" && b.limit ? Math.min(100, (b.amount / b.limit) * 100) : null;
  return h(
    "div",
    { class: "limit balance" },
    h("div", { class: "limit-head" }, h("span", { class: "limit-label" }, b.label), h("span", { class: "num balance-amount" }, text)),
    filled !== null
      ? h("div", { class: "bar", role: "meter", "aria-valuenow": Math.round(filled) }, h("span", { class: "fill", style: `width:${filled}%` }))
      : null,
    b.resets_at ? h("p", { class: "facts" }, `resets in ${duration(secondsUntil(b.resets_at))}`) : null,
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

function planEditor(a: AccountView, opts: StatusOptions): HTMLElement {
  const key = opts.planPrices[a.account.id] !== undefined ? a.account.id : a.provider;
  const current = opts.planPrices[key] ?? 0;
  const input = h("input", {
    type: "number",
    min: 0,
    step: 1,
    class: "num plan-input",
    value: current > 0 ? String(current) : "",
    placeholder: "0",
    "aria-label": "What this plan costs per month, in USD",
  }) as HTMLInputElement;
  input.addEventListener("change", () => {
    const v = Number(input.value);
    if (Number.isFinite(v) && v >= 0) opts.onPlanPrice(key, v);
  });
  const value =
    a.plan_value_multiple !== null && a.plan_value_multiple !== undefined
      ? h("span", { class: "plan-value num" }, `${a.plan_value_multiple.toFixed(1)}× the weekly price`)
      : null;
  return h(
    "div",
    { class: "plan-row" },
    h("span", { class: "row-label" }, "Plan"),
    h("span", { class: "plan-price" }, "$", input, h("span", { class: "muted small" }, "/mo")),
    value ?? h("span", { class: "muted small" }, "usage vs what you pay"),
  );
}

function details(a: AccountView, opts: StatusOptions): HTMLElement | null {
  const u = a.usage;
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
      row("Last 5 hours", `${tokens(total(u.last_5h))} tok`, usd(u.last_5h_cost_usd)),
      row("Last 7 days", `${tokens(total(u.last_7d))} tok`, usd(u.last_7d_cost_usd)),
    ),
    planEditor(a, opts),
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

function card(a: AccountView, opts: StatusOptions): HTMLElement {
  const who = a.account.label ?? (a.credential === "api_key" ? "Local sessions" : "Signed in");
  return h(
    "section",
    { class: `card provider-${a.provider}`, id: `card-${a.account.id}` },
    h(
      "header",
      { class: "card-head" },
      h("div", {}, h("h3", {}, a.provider_name), h("p", { class: "who" }, who)),
      h(
        "div",
        { class: "card-actions" },
        a.account.plan ? h("span", { class: "plan" }, a.account.plan) : null,
        h("button", { class: "link small", title: "Copy this card as a PNG", onclick: () => opts.onShare(a) }, "Share"),
      ),
    ),
    h("div", { class: "envs" }, ...a.environments.map((e) => h("span", { class: "chip", title: e.source_dir }, e.env_label))),
    a.limits.length === 0 && a.balances.length === 0
      ? h("p", { class: "muted small" }, a.credential === "api_key" ? "No plan limit: billed per token by your API provider." : "No limit reading yet.")
      : null,
    ...a.limits.map(meter),
    ...a.balances.map(balance),
    details(a, opts),
    ...a.warnings.map((w) => h("p", { class: "note" }, w)),
  );
}

type Group = "used-up" | "running-out" | "burning" | "unused";

const GROUP_TITLE: Record<Group, string> = {
  "used-up": "Used up",
  "running-out": "Running out",
  burning: "Burning fast",
  unused: "Use it or lose it",
};

type Pri = { group: Group; account: AccountView; limit: LimitView; note: string };

function groupOf(l: LimitView): Group | null {
  if (l.used_percent >= 100) return "used-up";
  const p = l.projection;
  if (p.hits_limit_before_reset && p.time_to_limit_secs !== null) return "burning";
  if (l.used_percent >= 70) return "running-out";
  const long = (l.window_seconds ?? 0) >= 86_400;
  const left = 100 - l.used_percent;
  if (long && left > 50 && p.seconds_to_reset !== null && p.seconds_to_reset > 0 && p.seconds_to_reset <= 86_400) return "unused";
  return null;
}

function prioritise(doc: StatusDocument): { items: Pri[]; attention: { account: AccountView; reason: string }[] } {
  const items: Pri[] = [];
  for (const account of doc.accounts) {
    for (const limit of account.limits) {
      const group = groupOf(limit);
      if (!group) continue;
      const reset = secondsUntil(limit.resets_at);
      const note =
        group === "used-up"
          ? reset !== null
            ? `back in ${duration(reset)}`
            : "waiting for the reset"
          : group === "burning" && limit.projection.time_to_limit_secs !== null
            ? `out in ${duration(limit.projection.time_to_limit_secs)}`
            : group === "unused"
              ? `${pct(100 - limit.used_percent)} left, resets in ${duration(reset)}`
              : reset !== null
                ? `${pct(limit.used_percent)} and resets in ${duration(reset)}`
                : pct(limit.used_percent);
      items.push({ group, account, limit, note });
    }
  }
  const order: Group[] = ["used-up", "running-out", "burning", "unused"];
  items.sort((a, b) => order.indexOf(a.group) - order.indexOf(b.group));

  const attention: { account: AccountView; reason: string }[] = [];
  for (const account of doc.accounts) {
    if (account.credential === "expired") attention.push({ account, reason: "sign-in expired; live refresh is off" });
    else if (account.credential === "missing") attention.push({ account, reason: "sign-in not found" });
    else if (account.limits.length === 0 && account.balances.length === 0) {
      attention.push({ account, reason: "no reading yet" });
    } else {
      const oldest = account.limits.reduce<string | null>((acc, l) => (!acc || l.observed_at < acc ? l.observed_at : acc), null);
      if (oldest && Date.now() - new Date(oldest).getTime() > 24 * 3600 * 1000) {
        attention.push({ account, reason: `last reading ${duration(Math.round((Date.now() - new Date(oldest).getTime()) / 1000))} ago` });
      }
    }
  }
  return { items, attention };
}

function prioritySection(doc: StatusDocument): HTMLElement | null {
  const { items, attention } = prioritise(doc);
  if (items.length === 0 && attention.length === 0) {
    if (doc.accounts.length === 0) return null;
    return h("p", { class: "all-clear" }, h("span", { class: "dot ok" }), "All clear — every account has a current reading and nothing is running low.");
  }
  const groups: Group[] = ["used-up", "running-out", "burning", "unused"];
  const blocks: HTMLElement[] = [];
  for (const g of groups) {
    const group = items.filter((i) => i.group === g);
    if (group.length === 0) continue;
    blocks.push(
      h("div", { class: `pri-group pri-${g}` },
        h("p", { class: "pri-title" }, GROUP_TITLE[g]),
        ...group.map((i) =>
        h(
          "button",
          {
            class: "pri-item",
            onclick: () => document.getElementById(`card-${i.account.account.id}`)?.scrollIntoView({ behavior: "smooth", block: "center" }),
          },
          h("span", { class: "pri-who" }, i.account.provider_name, i.account.account.label ? h("span", { class: "muted" }, ` · ${i.account.account.label}`) : null),
          h("span", { class: "pri-limit" }, i.limit.label),
          h("span", { class: "pri-note num" }, i.note),
        ),
      )),
    );
  }
  if (attention.length > 0) {
    blocks.push(
      h(
        "div",
        { class: "pri-group pri-attention" },
        ...attention.map((a) =>
          h(
            "div",
            { class: "pri-item static" },
            h("span", { class: "pri-who" }, a.account.provider_name, a.account.account.label ? h("span", { class: "muted" }, ` · ${a.account.account.label}`) : null),
            h("span", { class: "pri-note" }, a.reason),
          ),
        ),
      ),
    );
  }
  return h("section", { class: "priority" }, ...blocks);
}

export function renderStatus(doc: StatusDocument | null, opts?: Partial<StatusOptions>): HTMLElement {
  const o: StatusOptions = {
    planPrices: opts?.planPrices ?? {},
    onPlanPrice: opts?.onPlanPrice ?? (() => {}),
    showLabels: opts?.showLabels ?? true,
    onShare: opts?.onShare ?? (() => {}),
    notice: opts?.notice ?? null,
  };
  if (!doc) return h("div", { class: "empty" }, h("p", {}, "Reading usage…"));
  if (doc.accounts.length === 0) {
    return h(
      "div",
      { class: "empty" },
      h("h3", {}, "No sign-ins found"),
      h("p", { class: "muted" }, "Sign in to Claude Code, Codex or Cursor on this machine (or inside WSL) and the readout appears here."),
    );
  }
  const root = h("div", { class: "status" });
  const pri = prioritySection(doc);
  if (pri) root.append(pri);
  if (o.notice) root.append(h("p", { class: "notice" }, o.notice));
  const list = h("div", { class: "cards" }, ...doc.accounts.map((a) => card(a, o)));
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
  root.append(list);
  return root;
}
