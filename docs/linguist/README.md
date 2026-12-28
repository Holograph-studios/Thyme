# GitHub Linguist Submission Kit for Thyme

Everything needed to open a PR against [`github-linguist/linguist`](https://github.com/github-linguist/linguist) is staged here so it can be submitted as soon as adoption meets Linguist's requirements.

## Why We Haven't Opened the PR Yet

According to Linguist's `CONTRIBUTING.md`, a new general-purpose source extension must meet **all** of these before maintainers will merge it:

1. **Real-world adoption:** At least **2,000 indexed `.thyme` files** in the last year (excluding forks), reasonably distributed across unique `:user/:repo` repositories (historically ~200+ unique repos). Right now, Thyme was just released and has its first repo (`Aqua-code750/Thyme`).
2. **Extension collision note:** Searching GitHub for `extension:thyme` currently returns unrelated files:
   - **JBake / Thymeleaf** HTML templates (e.g., `templates/post.thyme`, `templates/index.thyme`)
   - **Xiaomi Android kernel** configs (`build.config.xiaomi.thyme` — codename `thyme`)
   
   Because of that overlap, Linguist will rely on Bayesian classifier samples (in `samples/Thyme/`) or may ask for clear disambiguation heuristics.

> **Tip:** Right now, `.gitattributes` (`*.thyme linguist-language=Thyme`) already labels `.thyme` files inside your own repos, and the VS Code extension (`thyme-language-0.1.0.vsix`) highlights both `.thyme` files and ```` ```thyme ```` Markdown code blocks.

## Files Ready in This Folder

- [`languages.yml`](languages.yml) — draft entry for `lib/linguist/languages.yml` (color `#22C55E`, `tm_scope: source.thyme`, `ace_mode: python`, interpreter `thyme`).
- [`grammars.yml`](grammars.yml) — grammar scope mapping referencing `editors/vscode-thyme`.
- [`samples/Thyme/riscv_pc.thyme`](samples/Thyme/riscv_pc.thyme) — representative sample file for Linguist's classifier and syntax tests.

## When You're Ready to Submit

1. Verify volume on GitHub Code Search: `https://github.com/search?q=extension%3Athyme+NOT+is%3Afork&type=code`
2. Fork `github-linguist/linguist`.
3. Add `docs/linguist/languages.yml` into `lib/linguist/languages.yml` (alphabetical order).
4. Add `https://github.com/Aqua-code750/Thyme` as a grammar submodule under `vendor/grammars/` and map `source.thyme`.
5. Copy `docs/linguist/samples/Thyme/` into `samples/Thyme/` (and add additional real-world `.thyme` samples from multiple repos).
6. Run Linguist's test suite (`bundle exec rake check_samples` / `bundle exec rake`) and open the PR with the GitHub search query link.
