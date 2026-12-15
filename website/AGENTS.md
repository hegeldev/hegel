# Website

The source of https://hegel.dev: an [Astro](https://astro.build/) site using
[Starlight](https://starlight.astro.build/) with the Rapide theme, deployed by
Vercel from `website/` on `main`.

## Commands

```bash
just website::setup   # npm ci
just website::serve   # dev server (alias: dev)
just website::build   # production build into dist/
just website::generate-workload-snippets
just website::check-workload-snippets
```

## Architecture

- **Deployment**: Vercel, configured in `vercel.json` and in `astro.config.mjs` through the `@astrojs/vercel` adapter (with web analytics). The Vercel project's root directory is `website/`.
- **Content**: Markdown/MDX in `src/content/docs/`; Starlight generates a page from each.
- **Sidebar**: `astro.config.mjs`, under `starlight({ sidebar: [...] })`.
- **API references**: `public/cpp/`, `public/typescript/`, `public/ocaml/`, `public/csharp/` and `public/fsharp/` are generated, served at hegel.dev/cpp, /typescript, /ocaml, /csharp and /fsharp. Never edit them by hand: the `release-<lang>-docs` jobs of `.github/workflows/ci.yml` rebuild them on every release of that frontend and commit them to `main` (`.github/scripts/push_<lang>_docs.py`).
- **Go module redirect**: `public/go/hegel.html` serves the `go-import` meta tag so `go get hegel.dev/go/hegel` resolves via [hegel-go-modproxy](https://github.com/hegeldev/hegel-go-modproxy), a GOPROXY that serves the module with its git-lfs files. `cleanUrls` in `vercel.json` serves it at `/go/hegel`.
- **Custom CSS**: `src/styles/style.css` overrides Starlight defaults (text color, line height, admonition styling). External sidebar links use the `.external-link` class, which appends the icon in `src/assets/external-link.svg`.
- **Images**: the Hedgel mascot images live in `src/assets/` and `public/`.
- **Git LFS**: `.gitattributes` stores every image and everything under `public/cpp/`, `public/typescript/`, `public/csharp/` and `public/fsharp/` in Git LFS, so a checkout without `git lfs` has pointer files there and the build fails. CI checks the site out with `lfs: true`, and the Vercel project has Git LFS enabled.

## CI

`.github/workflows/website.yml` builds the site. A change confined to `website/` runs only that job: the lints, component tests and release are skipped (see the `changes` job of `ci.yml`). The site is not a released component and needs no release file.

The Antithesis bank workload code blocks come from the runnable frontend examples. After editing an example, run `just website::generate-workload-snippets` and commit the updated blocks. The site job also runs when a bank example changes and checks that the blocks are updated.
