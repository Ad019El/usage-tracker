// Settings. Every change is saved immediately (no Save button) and the app refreshes.
import { api, type AppInfo, type Config, type Platform, type ProviderId, type TrayDisplay, type TrayIconSettings } from "./api";
import { h } from "./dom";

type Ctx = {
  config: Config;
  platform: Platform;
  info: AppInfo;
  /** Saves and resolves to the config as stored (the app may adjust it). */
  onChange: (c: Config) => Promise<Config>;
};

/** Store build: Windows owns "Start at login" (the package's startup task), and the user can
 * turn it off there, after which the app cannot turn it back on. The toggle shows what Windows
 * actually did and why. */
function storeAutostartField(c: Config, save: () => Promise<Config>, note: string | null): HTMLElement {
  const usual = "Windows lists it under Settings > Apps > Startup.";
  const el = field("Start at login", h("span"), note ?? usual);
  const hint = el.querySelector(".hint");
  const t = toggle(c.autostart, (v) => {
    c.autostart = v;
    void save().then(async (saved) => {
      c.autostart = saved.autostart;
      t.checked = saved.autostart;
      const fresh = await api.platform();
      if (hint) hint.textContent = fresh.autostart_note ?? usual;
    });
  });
  el.lastElementChild?.replaceWith(t);
  return el;
}

function field(label: string, control: HTMLElement, hint?: string): HTMLElement {
  return h("label", { class: "field" }, h("span", { class: "field-label" }, label, hint ? h("span", { class: "hint" }, hint) : null), control);
}

function toggle(checked: boolean, onChange: (v: boolean) => void, disabled = false): HTMLInputElement {
  const i = h("input", { type: "checkbox", class: "switch", checked, disabled });
  i.addEventListener("change", () => onChange(i.checked));
  return i;
}

function select<T extends string>(value: T, options: [T, string][], onChange: (v: T) => void): HTMLSelectElement {
  const s = h("select", {}, ...options.map(([v, l]) => h("option", { value: v, selected: v === value }, l)));
  s.addEventListener("change", () => onChange(s.value as T));
  return s;
}

function number(value: number, min: number, max: number, onChange: (v: number) => void): HTMLInputElement {
  const i = h("input", { type: "number", min, max, value, class: "num" });
  i.addEventListener("change", () => {
    const v = Math.round(Number(i.value));
    if (Number.isFinite(v)) onChange(Math.min(max, Math.max(min, v)));
  });
  return i;
}

function keyInput(value: string, onChange: (v: string) => void): HTMLInputElement {
  const i = h("input", { type: "password", value, class: "num key", autocomplete: "off", spellcheck: "false", placeholder: "not set" });
  i.addEventListener("change", () => onChange(i.value.trim()));
  return i;
}

const MAX_TRAY_ICONS = 3;

/** The icon the older single "Tray shows" setting described (mirrors the Rust mapping). */
function fromDisplay(d: TrayDisplay): TrayIconSettings {
  const base: TrayIconSettings = { tool: null, window: "any", value: "used_percent", style: "number", color: "level" };
  switch (d) {
    case "ring":
      return { ...base, style: "ring" };
    case "session_percent":
      return { ...base, window: "session" };
    case "weekly_percent":
      return { ...base, window: "weekly" };
    case "logo_only":
      return { ...base, style: "logo" };
    default:
      return base;
  }
}

/** Draws the real tray icon (rendered by the app) into a small canvas. */
function previewCanvas(icon: TrayIconSettings): { chip: HTMLElement; caption: HTMLElement } {
  const canvas = h("canvas", { class: "tray-preview", width: 64, height: 64, "aria-hidden": "true" }) as HTMLCanvasElement;
  const caption = h("span", { class: "hint tray-caption" });
  api
    .trayPreview(icon)
    .then((p) => {
      const ctx = canvas.getContext("2d");
      if (!ctx) return;
      canvas.width = p.size;
      canvas.height = p.size;
      ctx.putImageData(new ImageData(new Uint8ClampedArray(p.rgba), p.size, p.size), 0, 0);
      caption.textContent = p.tooltip;
    })
    .catch(() => {});
  return { chip: h("div", { class: "tray-chip" }, canvas), caption };
}

function trayIconsEditor(c: Config, save: () => void, tools: [ProviderId, string][]): HTMLElement {
  if (!c.tray_icons || c.tray_icons.length === 0) c.tray_icons = [fromDisplay(c.tray_display)];
  const root = h("div", { class: "tray-icons" });
  const redraw = () => root.replaceChildren(...build());
  const change = () => {
    save();
    redraw();
  };
  const build = (): HTMLElement[] => {
    const cards = c.tray_icons.map((icon, i) => {
      const toolSel = select<string>(icon.tool ?? "all", [["all", "All tools"], ...tools], (v) => {
        icon.tool = v === "all" ? null : (v as ProviderId);
        change();
      });
      const remove =
        c.tray_icons.length > 1
          ? h(
              "button",
              {
                class: "link small",
                onclick: () => {
                  c.tray_icons.splice(i, 1);
                  change();
                },
              },
              "Remove",
            )
          : null;
      return h(
        "div",
        { class: "tray-card" },
        (() => {
          const pv = previewCanvas(icon);
          return h(
            "div",
            { class: "tray-card-head" },
            pv.chip,
            h("div", { class: "tray-card-title" }, h("strong", {}, i === 0 ? "Main icon" : `Icon ${i + 1}`), pv.caption),
            remove,
          );
        })(),
        field("Follows", toolSel),
        field(
          "Limit",
          select(icon.window, [
            ["any", "Whichever is highest"],
            ["session", "5-hour"],
            ["weekly", "Weekly"],
            ["monthly", "Monthly"],
          ], (v) => ((icon.window = v), change())),
        ),
        field(
          "Shows",
          select(icon.value, [
            ["used_percent", "% used"],
            ["left_percent", "% left"],
            ["reset_in", "Time until reset"],
            ["cost_today", "Cost today"],
          ], (v) => ((icon.value = v), change())),
        ),
        field(
          "Style",
          select(icon.style, [
            ["number", "Number"],
            ["ring", "Ring"],
            ["ring_number", "Ring with number"],
            ["logo", "Logo only"],
          ], (v) => ((icon.style = v), change())),
        ),
        field(
          "Colour",
          select(icon.color, [
            ["level", "By level (green, amber, red)"],
            ["mono", "Plain"],
          ], (v) => ((icon.color = v), change())),
        ),
      );
    });
    const add =
      c.tray_icons.length < MAX_TRAY_ICONS
        ? h(
            "button",
            {
              class: "btn",
              onclick: () => {
                c.tray_icons.push({ tool: null, window: "weekly", value: "used_percent", style: "ring_number", color: "level" });
                change();
              },
            },
            "Add a tray icon",
          )
        : h("p", { class: "hint" }, `Up to ${MAX_TRAY_ICONS} icons.`);
    return [...cards, add];
  };
  redraw();
  return root;
}

export function renderSettings(ctx: Ctx): HTMLElement {
  const c = structuredClone(ctx.config);
  const save = () => ctx.onChange(structuredClone(c));
  const p = ctx.platform;

  const providers: [ProviderId, string, string][] = [
    ["claude", "Claude Code", "Limits from Claude Code's cache; live refresh asks api.anthropic.com for current numbers."],
    ["codex", "Codex", "Limits from Codex session logs; live refresh asks chatgpt.com."],
    ["cursor", "Cursor", "Cursor keeps no usage on disk: turn on live refresh to see limits (asks cursor.com)."],
    ["copilot", "GitHub Copilot", "Premium requests need live refresh (asks api.github.com with your editor's Copilot login)."],
    ["gemini", "Gemini CLI", "Tokens from local sessions; live refresh asks Google for quota (Workspace / Code Assist accounts)."],
    ["qwen", "Qwen Code", "Tokens and cost from local sessions."],
    ["opencode", "OpenCode", "Tokens and cost from local sessions (your own API keys, so no plan limit)."],
    ["openrouter", "OpenRouter", "Paste a management key for your credit balance and spend, or any key for that key's spend (or set OPENROUTER_API_KEY)."],
    ["zai", "z.ai GLM Coding Plan", "Add your API key below (or set Z_AI_API_KEY)."],
    ["kimi", "Kimi Code", "Add your API key below (or set KIMI_CODE_API_KEY)."],
    ["cline", "Cline", "Tokens and the cost Cline reports, from its task history in VS Code, Cursor or Windsurf."],
    ["roo", "Roo Code", "Tokens and the cost Roo Code reports, from its task history."],
    ["kilo", "Kilo Code", "Tokens and the cost Kilo Code reports, from its task history."],
    ["continue", "Continue", "Tokens per model from Continue's local usage log (VS Code and JetBrains)."],
    ["crush", "Crush", "Tokens and the cost Crush records per session, for every project it knows."],
    ["goose", "Goose", "Tokens, cache and cost per session from Goose's session database."],
  ];

  const thresholds = h("input", { type: "text", value: c.alerts.thresholds.join(", "), class: "num" });
  thresholds.addEventListener("change", () => {
    c.alerts.thresholds = thresholds.value
      .split(/[ ,]+/)
      .map(Number)
      .filter((n) => Number.isInteger(n) && n > 0 && n <= 100);
    save();
  });

  return h(
    "div",
    { class: "settings" },
    h(
      "section",
      { class: "group" },
      h("h3", {}, "Tools"),
      ...providers.map(([id, name, hint]) =>
        h(
          "div",
          { class: "provider" },
          field(name, toggle(c[id].enabled, (v) => ((c[id].enabled = v), save()))),
          field("Live refresh", toggle(c[id].live_refresh, (v) => ((c[id].live_refresh = v), save()), !c[id].enabled), hint),
          id === "zai" || id === "kimi" || id === "openrouter"
            ? field("API key", keyInput(c[id].api_key ?? "", (v) => ((c[id].api_key = v || null), save())))
            : null,
        ),
      ),
      p.os === "windows"
        ? field("Read WSL distributions", toggle(c.wsl.enabled, (v) => ((c.wsl.enabled = v), save())), "Each running distro is shown and counted in the total.")
        : null,
      p.os === "windows"
        ? field("Include stopped distros", toggle(c.wsl.include_stopped, (v) => ((c.wsl.include_stopped = v), save()), !c.wsl.enabled), "Reading a stopped distro starts it.")
        : null,
    ),
    h(
      "section",
      { class: "group" },
      h("h3", {}, "Alerts"),
      field("Notifications", toggle(c.alerts.enabled, (v) => ((c.alerts.enabled = v), save()))),
      field("Thresholds (%)", thresholds, "Once per crossing, e.g. 70, 90"),
      field("When a limit resets", toggle(c.alerts.on_reset, (v) => ((c.alerts.on_reset = v), save()))),
      field(
        "Burn-rate warning (minutes)",
        number(c.alerts.burn_rate_minutes, 0, 1440, (v) => ((c.alerts.burn_rate_minutes = v), save())),
        "Warn when the current pace hits the limit within this time. 0 = off",
      ),
      field(
        "Use it or lose it",
        toggle(c.alerts.use_it_or_lose_it, (v) => ((c.alerts.use_it_or_lose_it = v), save())),
        "A weekly or monthly limit that resets within 24 hours with more than half left",
      ),
      field("Sound", toggle(c.alerts.sound, (v) => ((c.alerts.sound = v), save())), "Off by default"),
    ),
    h(
      "section",
      { class: "group" },
      h("h3", {}, "Display"),
      h("p", { class: "hint" }, "Choose what each tray icon shows. Several icons let you watch, say, Claude's 5-hour and Codex's weekly side by side."),
      h("p", { class: "hint" }, "Open an account's Usage section to set what its plan costs per month; Tracker then shows whether the usage is worth it."),
      trayIconsEditor(c, save, providers.map(([id, name]) => [id, name] as [ProviderId, string])),
      field(
        "Theme",
        select(
          c.theme,
          [
            ["system", "Follow system"],
            ["dark", "Dark"],
            ["light", "Light"],
          ],
          (v) => ((c.theme = v), save()),
        ),
      ),
      field("Show account emails", toggle(c.show_account_labels, (v) => ((c.show_account_labels = v), save()))),
      field(
        "Privacy mode",
        toggle(c.privacy_mode, (v) => ((c.privacy_mode = v), save())),
        "Logo instead of numbers in the tray and no account emails, for screen sharing",
      ),
      field("Refresh every (seconds)", number(c.refresh_interval_secs, 15, 3600, (v) => ((c.refresh_interval_secs = v), save()))),
    ),
    h(
      "section",
      { class: "group" },
      h("h3", {}, "System"),
      p.store_build
        ? storeAutostartField(c, save, p.autostart_note)
        : field("Start at login", toggle(c.autostart, (v) => ((c.autostart = v), save()))),
      field("Write status.json", toggle(c.write_status_json, (v) => ((c.write_status_json = v), save())), `${ctx.info.data_dir}/status.json`),
      p.updater_compiled_in ? field("Check for updates daily", toggle(c.check_updates, (v) => ((c.check_updates = v), save()))) : null,
      h(
        "p",
        { class: "small muted" },
        p.wayland
          ? `Global shortcut: not available on Wayland. Bind “tracker-desktop --toggle” to a shortcut in your desktop settings.`
          : p.shortcut_registered
            ? `Global shortcut: ${p.shortcut_label} opens the readout.`
            : `Global shortcut ${p.shortcut_label} is in use by another app.`,
      ),
    ),
    h(
      "section",
      { class: "group" },
      h("h3", {}, "About"),
      h("p", { class: "small muted" }, `${ctx.info.name} ${ctx.info.version}. Reads only local files; nothing is sent anywhere except${p.updater_compiled_in ? " update checks" : ""} the live refreshes you turn on.${p.store_build ? " Updates come from the Microsoft Store." : ""}`),
      h(
        "p",
        { class: "small" },
        h("a", { href: "#", onclick: (e: Event) => (e.preventDefault(), api.open(`https://${ctx.info.domain}/`)) }, ctx.info.domain),
        " · ",
        h("a", { href: "#", onclick: (e: Event) => (e.preventDefault(), api.open(`mailto:${ctx.info.support_email}`)) }, ctx.info.support_email),
      ),
    ),
  );
}
