# Website (getmars.dev)

The public site for Mars. It is not part of the desktop: `setup.sh`, `packages.txt` and
`tools/install` never touch `www/`, so the root rules about stow, `setup.sh` and install paths
don't apply here. The shared-tree rules do: commit by path, and don't stash or reset files that
aren't yours.

## Layout

- `packages/`: a Bun workspace. `packages/web` is the site: Vite, React, Tailwind 4, motion.
  Pages are in `src/pages` (`landing/` is the home page, `mockups/` holds hero trials), shared
  pieces in `src/ui` and `src/components`, and the planet mark in `src/brand`.
- `packages/web/wrangler.jsonc`: served as static assets from Cloudflare Workers on
  `getmars.dev` and `www.getmars.dev`.
- `tools/web-mars`: the "try it" demo. It compiles the real shell UI (`src/mars-shell/ui`) to
  WebAssembly, so it changes whenever the shell does:
  - `stage.sh` copies the UI, `theme/corners.toml` and the shared plugin headers from the
    repo root, then lays `over/` (web stand-ins for windows, the bar and the terminal), `shim/`
    and `qmlstubs/` on top.
  - `build.sh` builds it with Qt 6.12.1 for wasm and emsdk. `TC` is the folder that holds
    `emsdk/` and `Qt/6.12.1` (default `~/.cache/mars/wasm-tc`).
  - `package.sh` writes the result to `packages/web/public/try` (gitignored).
  - `vm/` is the terminal's Buildroot machine (`BR`).
  - `demo/` builds the demo's data files.
- `tools/terrain`: turns MOLA elevation data into `public/terrain`. `tools/lettering`: the
  script lettering SVGs.

## Commands

From `packages/`: `bun install`, `bun run web:dev`, `bun run typecheck`, `bun run fmt-lint`
(Biome) and `bun run web:build`. Deploy only when asked: run `bunx wrangler deploy` in
`packages/web` after a build. `fmt-lint` rewrites every file under `packages/`, the packaged
demo in `public/try` included: to check your own work, run `bunx biome check --write PATH...`
on your files.

## What search engines and language models read

Most crawlers don't run JavaScript, so the build writes the page out for them:

- `web:build` ends with `prerender.ts`: it renders the home page (`src/entry-server.tsx`) into
  `dist/index.html`, and the browser takes that markup over (`hydrateRoot` in `main.tsx`)
  instead of drawing it again. So every component must render without a browser, and its
  first render there must match the one in the browser. A value only the browser knows (the
  time, the time zone, anything random) goes through `utils/useBrowserValue`.
- The same step writes the structured data in `<head>`, `llms.txt`, `llms-full.txt` and
  `sitemap.xml` (`src/seo`) from the data the page itself draws: `lib/about.ts`,
  `lib/release.ts`, `sections/facts/facts.ts` and `sections/index/everything.ts`. A fact the
  page states goes in one of those files, never only in a component, so the page and what
  crawlers read can't disagree.
- The title, description and social card are in `index.html`; the demo's are in
  `tools/web-mars/page/index.html`.
- An address that doesn't exist gets `public/404.html` with a real 404 (`wrangler.jsonc`), so
  a new page needs its own prerendered file, not only a route.

## Taking from the repo

The site describes this repo, so it takes its facts and look from here, not from copies:

- Product words: `src/mars-shell/GLOSSARY.md` and the other glossaries in `GLOSSARY-MAP.md`.
- Themes and colours: `theme/`.
- Icons, wallpapers and shell screens: the shell sources.

A copied value, such as the colour ramp in `src/lib/palette.ts`, drifts away from the desktop.
Read it from the repo at build time when you touch it.
