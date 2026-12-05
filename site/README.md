# tracker.quietbuilds.com

Static landing page: `index.html`, `styles.css`, `main.js`, `assets/`, `fonts/` (Geist, OFL).
No build step, no third-party scripts, no analytics, no audio. Serve the folder as-is (any static
host or CDN).

Preview locally: `npx serve site` or `python3 -m http.server -d site`.

Links that must resolve before launch (all on our domain, so they can be redirected server-side):

| Link | Points to |
|---|---|
| `/download/windows`, `/download/linux-appimage`, `/download/linux-deb` | latest release assets |
| `/updates/...` | Tauri updater JSON (see docs/PACKAGING.md) |
| `/privacy`, `/terms` | legal pages |

Effects follow docs/BRAND.md: dotted grid + cursor glow in the hero (canvas; static CSS dots when
reduced motion or touch), blur-up reveal, pill buttons with arrows. All disabled under
`prefers-reduced-motion`.
