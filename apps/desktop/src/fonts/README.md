# Symbols of JetBrains Mono

`@fontsource/jetbrains-mono` has the letters only. Without the arrows, box lines, prompt signs and
Powerline shapes, WebKitGTK looks through every font on the computer for each of them, which takes
up to 50 ms and draws them in another style.

Both files are cut from [JetBrains Mono 2.304](https://github.com/JetBrains/JetBrainsMono/releases/tag/v2.304)
with fonttools 4, once for `Regular`/`400` and once for `Bold`/`700`:

```sh
python3 -m fontTools.subset fonts/ttf/JetBrainsMono-Regular.ttf --flavor=woff2 --no-hinting \
  --layout-features='' --output-file=jetbrains-mono-symbols-400.woff2 \
  --unicodes=U+2190-21FF,U+2200-22FF,U+2300-23FF,U+2500-27BF,U+2B00-2BFF,U+E0A0-E0D4
```

`unicode-range` in `symbols.css` lists exactly the characters the files have.
Licence: SIL Open Font License 1.1, the text is in `public/third-party.txt`.
