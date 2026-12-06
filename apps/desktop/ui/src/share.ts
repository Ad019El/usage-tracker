// Share a card as a PNG. Everything is drawn on a canvas from the status document: no network,
// no extra dependency, and account emails only appear when the user has chosen to show them.
import type { AccountView, LimitView, StatusDocument } from "./api";
import { duration, pct, secondsUntil, usd } from "./format";

export const CARD_W = 1200;
export const CARD_H = 630;

const BG = "#0b0f17";
const FG = "#e8eef8";
const MUTED = "#8b98ad";
const TRACK = "#1b2433";

function levelColor(level: string): string {
  return level === "critical" ? "#f0616d" : level === "warn" ? "#f0a63c" : "#4fd1a1";
}

function rr(ctx: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, r: number) {
  const rad = Math.min(r, w / 2, h / 2);
  ctx.beginPath();
  ctx.moveTo(x + rad, y);
  ctx.arcTo(x + w, y, x + w, y + h, rad);
  ctx.arcTo(x + w, y + h, x, y + h, rad);
  ctx.arcTo(x, y + h, x, y, rad);
  ctx.arcTo(x, y, x + w, y, rad);
  ctx.closePath();
}

function ring(ctx: CanvasRenderingContext2D, cx: number, cy: number, r: number, used: number, color: string) {
  ctx.lineWidth = r * 0.28;
  ctx.strokeStyle = TRACK;
  ctx.beginPath();
  ctx.arc(cx, cy, r, 0, Math.PI * 2);
  ctx.stroke();
  ctx.strokeStyle = color;
  ctx.beginPath();
  ctx.arc(cx, cy, r, -Math.PI / 2, -Math.PI / 2 + (Math.PI * 2 * Math.min(100, Math.max(0, used))) / 100);
  ctx.stroke();
}

function top(account: AccountView): LimitView | null {
  return (
    account.limits
      .filter((l) => l.scope === "session" || l.scope === "weekly" || l.scope === "weekly_model")
      .sort((a, b) => b.used_percent - a.used_percent)[0] ??
    account.limits[0] ??
    null
  );
}

/** Draw one shareable card. Returns the canvas so callers can pick their own export. */
export function drawCard(account: AccountView, doc: StatusDocument, showLabels: boolean): HTMLCanvasElement {
  const canvas = document.createElement("canvas");
  canvas.width = CARD_W;
  canvas.height = CARD_H;
  const ctx = canvas.getContext("2d");
  if (!ctx) return canvas;

  ctx.fillStyle = BG;
  ctx.fillRect(0, 0, CARD_W, CARD_H);

  // Faint level glow behind the meter.
  const main = top(account);
  const color = main ? levelColor(main.projection.level) : MUTED;
  const glow = ctx.createRadialGradient(1020, 90, 10, 1020, 90, 520);
  glow.addColorStop(0, `${color}22`);
  glow.addColorStop(1, "transparent");
  ctx.fillStyle = glow;
  ctx.fillRect(0, 0, CARD_W, CARD_H);

  // Header: ring mark + wordmark.
  ring(ctx, 84, 78, 22, main?.used_percent ?? 0, color);
  ctx.fillStyle = FG;
  ctx.font = "600 30px system-ui, -apple-system, 'Segoe UI', sans-serif";
  ctx.fillText("Tracker", 122, 89);
  ctx.fillStyle = MUTED;
  ctx.font = "400 20px system-ui, -apple-system, 'Segoe UI', sans-serif";
  ctx.textAlign = "right";
  ctx.fillText(doc.app.version ? `v${doc.app.version}` : "", CARD_W - 72, 88);
  ctx.textAlign = "left";

  // Provider and account.
  ctx.fillStyle = FG;
  ctx.font = "700 64px system-ui, -apple-system, 'Segoe UI', sans-serif";
  ctx.fillText(account.provider_name, 72, 230);
  const who = showLabels && account.account.label ? account.account.label : "";
  const plan = [who, account.account.plan].filter(Boolean).join(" · ");
  if (plan) {
    ctx.fillStyle = MUTED;
    ctx.font = "400 26px system-ui, -apple-system, 'Segoe UI', sans-serif";
    ctx.fillText(plan, 74, 272);
  }

  // The headline: the limit closest to running out.
  if (main) {
    const p = main.projection;
    ctx.fillStyle = color;
    ctx.font = "800 150px system-ui, -apple-system, 'Segoe UI', sans-serif";
    const big = pct(main.used_percent);
    ctx.fillText(big, 68, 440);
    const bigW = ctx.measureText(big).width;
    ctx.fillStyle = MUTED;
    ctx.font = "500 28px system-ui, -apple-system, 'Segoe UI', sans-serif";
    ctx.fillText("used", 68 + bigW + 16, 440);
    ctx.fillStyle = FG;
    ctx.font = "500 30px system-ui, -apple-system, 'Segoe UI', sans-serif";
    ctx.fillText(main.label, 72, 492);

    // Bar with the even-pace tick.
    const barX = 72;
    const barY = 520;
    const barW = CARD_W - 144;
    const barH = 22;
    ctx.fillStyle = TRACK;
    rr(ctx, barX, barY, barW, barH, 11);
    ctx.fill();
    ctx.fillStyle = color;
    rr(ctx, barX, barY, Math.max(8, (barW * Math.min(100, main.used_percent)) / 100), barH, 11);
    ctx.fill();
    if (p.elapsed_fraction !== null && p.elapsed_fraction > 0.01 && p.elapsed_fraction < 0.99) {
      const x = barX + barW * p.elapsed_fraction;
      ctx.fillStyle = "#ffffffcc";
      ctx.fillRect(x - 1.5, barY - 7, 3, barH + 14);
    }

    // Facts under the bar: reset, pace, projection.
    const facts: string[] = [];
    const reset = secondsUntil(main.resets_at);
    if (reset !== null) facts.push(`resets in ${duration(reset)}`);
    if (p.pace !== null && p.pace > 0) facts.push(`pace ${p.pace.toFixed(1)}×`);
    if (p.projected_percent_at_reset !== null) {
      facts.push(`~${Math.round(Math.min(p.projected_percent_at_reset, 999))}% at reset`);
    }
    ctx.fillStyle = MUTED;
    ctx.font = "400 24px system-ui, -apple-system, 'Segoe UI', sans-serif";
    ctx.fillText(facts.join("   ·   "), 72, 572);

    if (p.hits_limit_before_reset && p.time_to_limit_secs !== null) {
      ctx.textAlign = "right";
      ctx.fillStyle = "#f0616d";
      ctx.font = "600 26px system-ui, -apple-system, 'Segoe UI', sans-serif";
      ctx.fillText(`limit in ${duration(p.time_to_limit_secs)}`, CARD_W - 72, 440);
      ctx.textAlign = "left";
    }
  }

  // Environment chips (Windows · WSL · Linux) and today's spend, bottom right.
  let rightY = 470;
  ctx.textAlign = "right";
  ctx.fillStyle = MUTED;
  ctx.font = "400 22px system-ui, -apple-system, 'Segoe UI', sans-serif";
  const envs = [...new Set(account.environments.map((e) => e.env_label))].slice(0, 3);
  if (envs.length > 1) {
    ctx.fillText(envs.join(" + "), CARD_W - 72, rightY);
    rightY += 34;
  }
  if (account.usage.calls_7d > 0) {
    ctx.fillText(`7 days: ${usd(account.usage.last_7d_cost_usd)} of tokens`, CARD_W - 72, rightY);
    rightY += 34;
  }
  if (account.balances.length > 0) {
    const b = account.balances[0];
    const text =
      b.kind === "available"
        ? `${b.label}: ${b.unit === "usd" ? usd(b.amount) : Math.round(b.amount)} left`
        : `${b.label}: ${b.unit === "usd" ? usd(b.amount) : Math.round(b.amount)}`;
    ctx.fillText(text, CARD_W - 72, rightY);
  }
  ctx.textAlign = "left";

  // Footer.
  ctx.fillStyle = "#5a677d";
  ctx.font = "400 20px system-ui, -apple-system, 'Segoe UI', sans-serif";
  ctx.fillText("tracker.quietbuilds.com  ·  free, MIT, no account", 72, CARD_H - 16);
  return canvas;
}

function download(blob: Blob, name: string) {
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

/** Copy the card to the clipboard as a PNG, falling back to a download. */
export async function shareCard(account: AccountView, doc: StatusDocument, showLabels: boolean): Promise<string> {
  const canvas = drawCard(account, doc, showLabels);
  const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, "image/png"));
  if (!blob) throw new Error("could not draw the card");
  const name = `tracker-${account.provider}.png`;
  const CI = (window as unknown as { ClipboardItem?: typeof ClipboardItem }).ClipboardItem;
  try {
    if (!CI || !navigator.clipboard?.write) throw new Error("no clipboard");
    await navigator.clipboard.write([new CI({ "image/png": blob })]);
    return "Card copied to the clipboard";
  } catch {
    download(blob, name);
    return `Clipboard is not available here; saved ${name}`;
  }
}
