# Making Thyme Official Across Platforms

This repo already includes everything needed for **Thyme** syntax highlighting and GitHub attribution locally (`editors/vscode-thyme/syntaxes/thyme.tmLanguage.json` and `.gitattributes`). Because third-party platforms control their own registries, each one requires an upstream submission once your GitHub repository is public and active.

## 1. GitHub Language Detection & Code Block Highlighting (GitHub Linguist)

GitHub uses [Linguist](https://github.com/github-linguist/linguist) (powered by TextMate grammars!) to color repositories and ```` ```thyme ```` code blocks.

- **Already done in this repo:** `.gitattributes` maps `*.thyme` to `Thyme`, and `editors/vscode-thyme/syntaxes/thyme.tmLanguage.json` provides the TextMate grammar.
- **To get accepted upstream in `github-linguist/linguist`:**
  1. Wait until Thyme has real public usage across multiple GitHub repositories (Linguist generally asks for significant adoption, historically ~200+ unique repos/users).
  2. Host the TextMate grammar publicly (this repo works!).
  3. Open a PR adding `Thyme` to `lib/linguist/languages.yml` (extension `.thyme`, color e.g. `#22C55E`, `tm_scope: source.thyme`, `ace_mode: python`) and add samples under `samples/Thyme/`.

## 2. VS Code Marketplace

Package and publish the extension in `editors/vscode-thyme/`:

```bash
cd editors/vscode-thyme
npx @vscode/vsce package
npx @vscode/vsce publish
```

That gives VS Code users both `.thyme` file highlighting and ```` ```thyme ```` Markdown code block highlighting.

## 3. Open VSX (Cursor, Windsurf, VSCodium, Gitpod, Theia)

Publish the same `.vsix` to [Open VSX](https://open-vsx.org/) so VS Code forks also pick up Thyme automatically:

```bash
npx ovsx publish editors/vscode-thyme/thyme-language-0.1.0.vsix
```

## 4. TextMate-Compatible Editors & Web Highlighters

The single grammar at `editors/vscode-thyme/syntaxes/thyme.tmLanguage.json` works directly with:
- **Shiki** (Astro, VitePress, Nextra, Docusaurus, GitHub-style docs)
- **Zed** (via Tree-sitter or TextMate extension)
- **Sublime Text** (via `.sublime-syntax` conversion)
- **Highlight.js / Prism.js** (submit a PR with a language definition for web forums/blogs)
- **Pygments** (Python docs, Sphinx, GitLab/Bitbucket tooling)

## 5. Rust Ecosystem (crates.io) & Package Managers

Once the repo is live on GitHub:
- Publish `thyme-ast`, `thyme-lexer`, `thyme-parser`, `thyme-emu`, and `thyme-cli` to [crates.io](https://crates.io/) so anyone can run `cargo install thyme-cli`.
- Submit prebuilt release binaries from `.github/workflows/ci.yml` to **winget** (Windows), **Homebrew** (macOS/Linux), and **Scoop** (Windows).
