export function duration(secs: number | null | undefined): string {
  if (secs === null || secs === undefined) return "–";
  if (secs < 60) return "<1m";
  const mins = Math.floor(secs / 60);
  const d = Math.floor(mins / 1440);
  const h = Math.floor((mins % 1440) / 60);
  const m = mins % 60;
  if (d > 0) return `${d}d ${h}h`;
  if (h > 0) return `${h}h ${m}m`;
  return `${m}m`;
}

export function tokens(n: number): string {
  if (n >= 1e9) return `${(n / 1e9).toFixed(1)}B`;
  if (n >= 1e6) return `${(n / 1e6).toFixed(1)}M`;
  if (n >= 1e3) return `${(n / 1e3).toFixed(1)}k`;
  return String(n);
}

export function usd(n: number): string {
  return n >= 100 ? `$${n.toFixed(0)}` : `$${n.toFixed(2)}`;
}

export function pct(n: number): string {
  return `${Math.round(n)}%`;
}

/** A balance or spend amount in its own unit. */
export function amount(n: number, unit: "usd" | "credits" | "requests" | "tokens"): string {
  switch (unit) {
    case "usd":
      return usd(n);
    case "credits":
      return `${Math.round(n)} credits`;
    case "requests":
      return `${Math.round(n)} requests`;
    case "tokens":
      return `${tokens(n)} tok`;
  }
}

export function total(t: {
  input: number;
  output: number;
  cache_write: number;
  cache_write_1h: number;
  cache_read: number;
}): number {
  return t.input + t.output + t.cache_write + t.cache_write_1h + t.cache_read;
}

export function weekday(date: string): string {
  return new Date(`${date}T12:00:00`).toLocaleDateString(undefined, { weekday: "narrow" });
}

export function clock(iso: string): string {
  return new Date(iso).toLocaleTimeString(undefined, { hour: "2-digit", minute: "2-digit" });
}

/** Seconds until `iso`, counted from now (for live countdowns between refreshes). */
export function secondsUntil(iso: string | null): number | null {
  if (!iso) return null;
  return Math.max(0, Math.round((new Date(iso).getTime() - Date.now()) / 1000));
}
