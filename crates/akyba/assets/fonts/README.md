# Fonts

Bundled so Akyba never loads a font from the network. Both faces are OFL 1.1 with no Reserved Font
Name; each licence sits beside its files.

- **Oxanium** (`OFL-Oxanium.txt`): Light, Regular, Medium, SemiBold and Bold are the static files
  of [release 2.000](https://github.com/sevmeyer/oxanium/releases/tag/2.000), unchanged.
  `Oxanium-Text350.ttf` (running text) and `Oxanium-Button450.ttf` (names) are instances of that
  release's variable font at weights 350 and 450: GPUI draws a variable font only at its default
  weight, so an in-between weight needs a file of its own. Their names don't claim to be one of
  Oxanium's styles (family Oxanium, style "Text 350" or "Button 450", PostScript name
  `Oxanium-Text350` or `Oxanium-Button450`). To make one again, from the repo's root:

  ```sh
  uv run scripts/fonts/oxanium-instance.py "path/to/oxanium-2.000/fonts/variable/Oxanium[wght].ttf" 350 "Text 350"
  ```

- **JetBrains Mono** (`OFL-JetBrainsMono.txt`): Regular and Bold, instanced from its variable font
  with fontTools.
