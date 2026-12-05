// Docs page: theme toggle, highlight the section in view, filter sections, copy code.
(() => {
  const root = document.documentElement;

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
  });

  // Highlight the nav link of the section currently in view.
  const links = new Map([...document.querySelectorAll(".docs-nav nav a")].map((a) => [a.getAttribute("href").slice(1), a]));
  const sections = [...document.querySelectorAll(".doc[id]")];
  if ("IntersectionObserver" in window) {
    const io = new IntersectionObserver(
      (entries) => {
        for (const e of entries) {
          if (!e.isIntersecting) continue;
          links.forEach((a) => a.classList.remove("active"));
          links.get(e.target.id)?.classList.add("active");
        }
      },
      { rootMargin: "-20% 0px -70% 0px" },
    );
    sections.forEach((s) => io.observe(s));
  }

  // Search: hide sections (and their nav links) that don't match.
  const search = document.querySelector("[data-docs-search]");
  const empty = document.querySelector("[data-docs-empty]");
  search?.addEventListener("input", () => {
    const q = search.value.trim().toLowerCase();
    let shown = 0;
    for (const s of sections) {
      const text = (s.textContent + " " + (s.dataset.keywords || "")).toLowerCase();
      const match = !q || text.includes(q) || s.id === "intro";
      s.hidden = !match;
      links.get(s.id)?.toggleAttribute("hidden", !match);
      if (match && s.id !== "intro") shown++;
    }
    if (empty) empty.hidden = !q || shown > 0;
  });

  // Copy buttons.
  document.querySelectorAll("[data-copy]").forEach((btn) => {
    btn.addEventListener("click", async () => {
      const code = btn.closest(".code-block")?.querySelector("code")?.textContent ?? "";
      try {
        await navigator.clipboard.writeText(code);
        btn.textContent = "Copied";
      } catch {
        btn.textContent = "Copy failed";
      }
      setTimeout(() => (btn.textContent = "Copy"), 1500);
    });
  });
})();
