# Screenshots

Window cut-outs for the root README. Marketing hero / feature banners live in [`docs/assets/readme/`](../docs/assets/readme/).

## Current set

| File | View |
|------|------|
| `full-home.png` | BetterDesk **Client** (full) — default branding, demo peers |
| `support-home.png` | BetterDesk **Support Agent** — default branding (natural window size) |
| `support-pairing.png` | Support Agent — **Connect with a code** (demo host + pairing code) |
| `branding-example-full.png` | Full Client with **example** org branding (Insolve) + demo IDs/peers |
| `branding-example-support.png` | Support Agent with **example** org branding (Insolve) + demo ID |

Do **not** ship connection-error dialogs as README previews.

## Demo data seed

Use fictional values only (never real customer hostnames, keys, or personal IDs):

- Peers / aliases: `BD-DEMO-WIN01`, `BD-DEMO-UBU01`, `BD-DEMO-MAC01`
- Demo remote ID example: `111222333`
- Network / pairing host: `demo.betterdesk.local` / `https://demo.betterdesk.local`
- Pairing code example: `AB12CD`
- Default branding for captures: **BetterDesk** (English UI).
- Custom org branding examples (`branding-example-*.png`): keep the real org look (e.g. Insolve logo/colors/contacts) but replace every peer hostname and ID with fictional demo values before publishing.

## Capture rules

1. Prefer **English** UI (`lang = en`).
2. Capture the **app window only** — crop wallpaper / taskbar / other apps.
3. Keep Support Agent at its **natural** compact size (do not stretch the window for screenshots).
4. Show **both** SKUs in README visuals (Full Client + Support Agent).
