# Website (getmars.dev)

The public site for Mars. It is not part of the desktop: `setup.sh`, `packages.txt` and
`tools/install` never touch `www/`, so the root rules about stow, `setup.sh` and install paths
don't apply here. The shared-tree rules do: commit by path, and don't stash or reset files that
aren't yours.

## Layout

- `packages/`: a Bun workspace. `packages/web` is the site: Astro (static output), Tailwind 4,
  and Preact for the two parts that hold state. In `packages/web/src`:
  - `pages/`: one file per address, `llms.txt` and `sitemap.xml` included.
  - `layouts/Page.astro`: everything in `<head>`.
  - `landing/`: the home page, one folder or file per section.
  - `ui/`: pieces sections share. `browser/`: code that runs in the visitor's browser and more
    than one section uses. `theme/`: colour schemes and springs, worked out at build time.
  - `data/`: every fact the page states. `seo/`: what crawlers read, built from `data/`.
- `packages/web/wrangler.jsonc`: served as static assets from Cloudflare Workers on
  `getmars.dev` and `www.getmars.dev`. `packages/web/worker` answers what isn't a file:
  `/download` and `/download.sha256` redirect to the newest ISO, which `latest.json` in the ISO
  bucket names (mars-packages' `tools/publish-iso` writes it), so a release changes nothing here.
- `tools/web-mars`: the "try it" demo. It compiles the real shell UI (`src/mars-shell/ui`) to
  WebAssembly, so it changes whenever the shell does:
  - `build.sh` configures `src/mars-shell/ui` itself (an `if(EMSCRIPTEN)` target, see
    `src/mars-shell/ui/src/browser/CONTEXT.md`) with Qt 6.12.1 for wasm and emsdk into
    `~/.cache/mars/web-build` (`BUILD`). `TC` is the folder that holds `emsdk/` and `Qt/6.12.1`
    (default `~/.cache/mars/wasm-tc`). `reach.py` lists the QML files the demo leaves out;
    `fonts/`, `icons/` and `qmlstubs/` are the browser's assets. The Nerd Font in `fonts/` is
    trimmed to the glyphs the shell and the demo use: run `fonts.py` after adding an icon, or it
    shows blank. `.github/workflows/web-demo.yml` builds the demo when the shell UI changes.
  - `package.sh` writes the result to `packages/web/public/try` (gitignored).
  - `publish.sh` uploads that folder as `try.tar.zst` to the `web-demo` release, where the
    website's CI takes it from. Run it after every `package.sh` whose result should go live.
  - `vm/` is the terminal's Buildroot machine (`BR`). `vm/snapshot.mjs` boots it once while
    packaging and saves it with a shell at its prompt, so the page resumes it instead of booting.
  - `page/` is the browser's side: `demo-core.js` answers as `mars-core`, with `demo-live.js`
    (Wi-Fi, Bluetooth, calendar) and `demo-files.js` (Files, the image viewer). Its data must
    keep the shapes the real modules publish: a stale shape shows as an empty or "off" panel.
  - `demo/` builds the demo's data files.
- `tools/terrain`: turns MOLA elevation data into `public/terrain`. `tools/lettering`: the
  script lettering SVGs.

## Commands

From `packages/`: `bun install`, `bun run web:dev`, `bun run typecheck`, `bun run fmt-lint`
(Biome) and `bun run web:build`. Node 22.23 or newer is needed. A push to `main` that touches
`packages/` or `theme/schemes/` deploys the site (`.github/workflows/website.yml`: lint,
typecheck, build with the demo from the `web-demo` release, then `wrangler deploy`); pull
requests get the checks only. To deploy by hand, only when asked, run `bunx wrangler deploy` in
`packages/web` after a build. `fmt-lint` rewrites every file under `packages/`, the packaged
demo in `public/try` included: to check your own work, run `bunx biome check --write PATH...`
on your files.

Tests, from the repo root: `node --test 'www/tools/web-mars/test/*.test.mjs'` (the demo's page),
`python3 www/tools/web-mars/test/test_mars_mux.py` (the terminal's mars-mux, compiled with `cc`)
and `node www/tools/install-report/test.mjs` (the install report page).

## Keeping it fast

`web:build` ends with `tools/budget.ts`, which fails the build when the page, the scripts it
starts with, all scripts together or the preloaded fonts outgrow their limit (compressed
sizes). Raise a limit only for something the visitor gets for it.

- A section is an `.astro` file and ships no script. One that reacts to the visitor adds a
  `<script>` that imports a plain `.ts` module and finds its elements by `data-` attributes.
- Preact is for a part whose markup follows its state (the headline words, the launcher box).
  Give it `client:idle` or `client:visible`, never `client:load`.
- Work below the fold waits for `browser/inView.ts`. Animation loops stop when their springs
  rest or the element leaves the screen.
- Motion is CSS or the Web Animations API, with curves from `theme/springCurve.ts`. No
  animation library.
- Images go through `astro:assets` (`ui/Screenshot.astro`), so they get AVIF, WebP and a
  `srcset`. Fonts are the two preloaded Latin files named in `astro.config.ts`.
- CSS is inlined into the page, and the schemes' colours are `data-scheme` rules written at
  build time.

## What search engines and language models read

Most crawlers don't run JavaScript. The build writes every page as HTML, and the home page's
structured data, `llms.txt`, `llms-full.txt` and `sitemap.xml` (`src/seo`) come from the data
the page itself draws: `data/about.ts`, `data/release.ts`, `data/facts.ts` and
`data/everything.ts`. A fact the page states goes in one of those files, never only in a
component, so the page and what crawlers read can't disagree.

- The title, description and social card are in `pages/index.astro`; the demo's are in
  `tools/web-mars/page/index.html`.
- An address that doesn't exist gets `pages/404.astro` with a real 404 (`wrangler.jsonc`).

## Taking from the repo

The site describes this repo, so it takes its facts and look from here, not from copies:

- Product words: `src/mars-shell/GLOSSARY.md` and the other glossaries in `GLOSSARY-MAP.md`.
- Themes and colours: `theme/`. `theme/schemes.ts` reads `theme/schemes/*.toml` at build time;
  only the site's own `mars` scheme is written there.
- Icons, wallpapers and shell screens: the shell sources.
