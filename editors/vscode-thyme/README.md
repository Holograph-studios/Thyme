# Thyme for VS Code

Syntax highlighting for **Thyme** (`.thyme` files **and** fenced ```` ```thyme ```` code blocks in Markdown).

## Install Locally

Copy this folder into your VS Code extensions directory:

- **Windows (PowerShell):**
  ```powershell
  Copy-Item -Recurse editors\vscode-thyme "$env:USERPROFILE\.vscode\extensions\thyme-lang.thyme-language-0.1.1"
  ```
- **macOS / Linux:**
  ```bash
  cp -r editors/vscode-thyme ~/.vscode/extensions/thyme-lang.thyme-language-0.1.1
  ```

Then reload VS Code (`Developer: Reload Window`).

## Package / Publish to VS Code Marketplace

```bash
cd editors/vscode-thyme
npx @vscode/vsce package   # produces thyme-language-0.1.1.vsix
npx @vscode/vsce publish   # requires a Marketplace PAT for publisher "thyme-lang"
```
