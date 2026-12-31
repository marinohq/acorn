# Community looks and extensions

Extensions are in `extensions/`. See [docs/building-plugins.md](../docs/building-plugins.md) for how to write and share one. `extension-format/` has a JSON Schema and test cases for other programs that want to read them ([format](../docs/extension-format.md)). The rest of this page is about looks.

A look is a complete appearance for Acorn: colours, corner radius, density, backdrop, solid or glass panels, tab style and font settings. Each one is a small JSON file in `looks/`.

## Use one

Open **Appearance → Looks** and pick a card. To use a look someone sent you, choose **Add a look** and paste the code, the JSON or an `https://` address.

## Share yours

1. Set Acorn up the way you like it.
2. Open **Appearance → Looks → Share mine** and copy the JSON.
3. Save it as `community/looks/<your-look>.json`, using lowercase letters, digits and dashes.
4. Run `pnpm community` in `apps/desktop`. It checks the file and rebuilds `looks/index.json`.
5. Open a pull request.

You can also host looks anywhere that serves files over HTTPS, such as your own Git repository. Give people the address of one look, or of a JSON list of looks.

## Rules

- Text has to be readable: 4.5:1 contrast for the interface text, accent and danger colours, the terminal text (also when selected) and the terminal colours. Colour 0 is free, and colour 8, which is meant to be faint, needs 3:1.
- The name isn't taken by another look.
- Don't use someone's trademark or a real person's name as the look's name.
- Looks are shared under the project's license, MIT OR Apache-2.0.

Looks can't contain CSS, images, links or code. Acorn ignores anything it doesn't recognize, so a look can't change what the app does or hide a security warning.
