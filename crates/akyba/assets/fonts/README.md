# Fonts

Bundled so Akyba never loads a font from the network. Both faces are OFL 1.1 with no Reserved Font
Name; each licence sits beside its files.

- **Oxanium** (`OFL-Oxanium.txt`): Light, Regular, Medium, SemiBold and Bold are the static files
  of [release 2.000](https://github.com/sevmeyer/oxanium/releases/tag/2.000), unchanged.
  `Oxanium-Button450.ttf` is an instance of that release's variable font at weight 450, for buttons:
  GPUI draws a variable font only at its default weight, so the in-between weight needs a file of its
  own. Its names don't claim to be one of Oxanium's styles (family Oxanium, style "Button 450",
  PostScript name `Oxanium-Button450`). To make it again, from the repo's root:

  ```sh
  uv run scripts/fonts/oxanium-450.py "path/to/oxanium-2.000/fonts/variable/Oxanium[wght].ttf"
  ```

- **JetBrains Mono** (`OFL-JetBrainsMono.txt`): Regular and Bold, instanced from its variable font
  with fontTools.
