// tracker.quietbuilds.com: theme toggle, hero dot grid, product peek animation, copy button,
// code tabs. No analytics, no third-party scripts, no audio.
(() => {
  const root = document.documentElement;
  root.classList.add("js");
  const reduced = matchMedia("(prefers-reduced-motion: reduce)").matches;
  const finePointer = matchMedia("(hover: hover) and (pointer: fine)").matches;

  /* Theme (dark by default) */
  const toggle = document.querySelector(".theme-toggle");
  const syncToggle = () =>
    toggle?.setAttribute("aria-label", root.dataset.theme === "dark" ? "Switch to light theme" : "Switch to dark theme");
  syncToggle();
  toggle?.addEventListener("click", () => {
    root.dataset.theme = root.dataset.theme === "dark" ? "light" : "dark";
    try {
      localStorage.setItem("theme", root.dataset.theme);
    } catch {}
    syncToggle();
    drawDots();
  });

  /* Hero dot grid: dots near the cursor light up in the accent colour. */
  const canvas = document.querySelector(".dots");
  const hero = document.querySelector(".hero");
  const ctx = canvas?.getContext("2d");
  const GAP = 24;
  const RADIUS = 180;
  let pointer = null;
  let frame = 0;

  function drawDots() {
    if (!ctx || !canvas) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const w = canvas.clientWidth;
    const h = canvas.clientHeight;
    if (canvas.width !== Math.round(w * dpr) || canvas.height !== Math.round(h * dpr)) {
      canvas.width = Math.round(w * dpr);
      canvas.height = Math.round(h * dpr);
    }
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    const css = getComputedStyle(root);
    const dot = css.getPropertyValue("--dot").trim();
    const lit = css.getPropertyValue("--dot-lit").trim();
    for (let y = GAP / 2; y < h; y += GAP) {
      for (let x = GAP / 2; x < w; x += GAP) {
        let a = 0;
        if (pointer) a = Math.max(0, 1 - Math.hypot(x - pointer.x, y - pointer.y) / RADIUS);
        ctx.fillStyle = a > 0.01 ? `rgba(${lit}, ${0.18 + a * 0.7})` : `rgba(${dot}, 0.13)`;
        ctx.beginPath();
        ctx.arc(x, y, 1 + a * 0.9, 0, Math.PI * 2);
        ctx.fill();
      }
    }
  }

  if (ctx && hero) {
    drawDots();
    let resizeTimer = 0;
    window.addEventListener("resize", () => {
      clearTimeout(resizeTimer);
      resizeTimer = setTimeout(drawDots, 100);
    });
    if (!reduced && finePointer) {
      hero.addEventListener("pointermove", (e) => {
        const r = canvas.getBoundingClientRect();
        pointer = { x: e.clientX - r.left, y: e.clientY - r.top };
        cancelAnimationFrame(frame);
        frame = requestAnimationFrame(drawDots);
      });
      hero.addEventListener("pointerleave", () => {
        pointer = null;
        cancelAnimationFrame(frame);
        frame = requestAnimationFrame(drawDots);
      });
    }
  }

  /* Product peek: example numbers rise slowly, colours follow the meter bands. */
  const meters = [...document.querySelectorAll("[data-meter]")].map((el) => ({
    el,
    from: Number(el.dataset.from),
    to: Number(el.dataset.to),
    reset: Number(el.dataset.reset),
    pct: el.querySelector(".meter-pct"),
    bar: el.querySelector(".bar i"),
    resetText: el.querySelector("[data-reset-text]"),
  }));
  const warn = document.querySelector(".peek-warn");
  const priRunning = document.querySelector("[data-pri-running]");
  const clock = document.querySelector("[data-clock]");
  const duration = (s) => {
    const m = Math.floor(s / 60);
    const d = Math.floor(m / 1440);
    const h = Math.floor((m % 1440) / 60);
    return d > 0 ? `${d}d ${h}h` : h > 0 ? `${h}h ${m % 60}m` : `${m % 60}m`;
  };

  function paint(t) {
    for (const m of meters) {
      const v = m.from + (m.to - m.from) * t;
      m.pct.textContent = `${Math.round(v)}%`;
      m.bar.style.width = `${v}%`;
      m.el.classList.toggle("warn", v >= 70 && v <= 90);
      m.el.classList.toggle("crit", v > 90);
      if (m.resetText) m.resetText.textContent = duration(Math.max(60, m.reset - t * 2400));
    }
    if (warn && meters[0]) warn.hidden = meters[0].from + (meters[0].to - meters[0].from) * t < 70;
    if (priRunning && meters[0]) {
      const v = Math.round(meters[0].from + (meters[0].to - meters[0].from) * t);
      priRunning.textContent = `5-hour ${v}%`;
    }
    if (clock) {
      const mins = 14 * 60 + 32 + Math.floor(t * 40);
      clock.textContent = `${String(Math.floor(mins / 60)).padStart(2, "0")}:${String(mins % 60).padStart(2, "0")}`;
    }
  }

  if (reduced || !meters.length) {
    paint(1);
  } else {
    const LOOP = 16000;
    const start = performance.now();
    let running = true;
    const peek = document.querySelector(".peek");
    if (peek && "IntersectionObserver" in window) {
      new IntersectionObserver(([e]) => {
        const wasRunning = running;
        running = e.isIntersecting;
        if (running && !wasRunning) requestAnimationFrame(tick);
      }).observe(peek);
    }
    function tick(now) {
      if (!running) return;
      const p = ((now - start) % LOOP) / LOOP;
      paint(p < 0.85 ? 1 - Math.pow(1 - p / 0.85, 2) : 1);
      requestAnimationFrame(tick);
    }
    requestAnimationFrame(tick);
  }

  /* Whole tiles are clickable (inner links and buttons keep their own targets). */
  document.querySelectorAll(".tile[data-href]").forEach((tile) => {
    tile.addEventListener("click", (e) => {
      if (e.target.closest("a, button")) return;
      const href = tile.dataset.href;
      if (href.startsWith("#")) document.querySelector(href)?.scrollIntoView({ behavior: reduced ? "auto" : "smooth" });
      else window.location.href = href;
    });
  });

  /* Copy command */
  const status = document.querySelector("[data-copy-status]");
  document.querySelectorAll("[data-copy]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(btn.dataset.copy);
        btn.classList.add("copied");
        if (status) status.textContent = "Copied to clipboard";
        setTimeout(() => btn.classList.remove("copied"), 1600);
      } catch {
        if (status) status.textContent = "Copy failed";
      }
    });
  });

  /* Code tabs (keyboard: arrow keys move between tabs) */
  document.querySelectorAll("[data-tabs]").forEach((box) => {
    const tabs = [...box.querySelectorAll('[role="tab"]')];
    const select = (tab) => {
      for (const t of tabs) {
        const on = t === tab;
        t.setAttribute("aria-selected", String(on));
        t.tabIndex = on ? 0 : -1;
        box.querySelector(`#${t.getAttribute("aria-controls")}`).hidden = !on;
      }
    };
    tabs.forEach((tab, i) => {
      tab.addEventListener("click", () => select(tab));
      tab.addEventListener("keydown", (e) => {
        if (e.key !== "ArrowRight" && e.key !== "ArrowLeft") return;
        const next = tabs[(i + (e.key === "ArrowRight" ? 1 : tabs.length - 1)) % tabs.length];
        select(next);
        next.focus();
      });
    });
  });
})();
