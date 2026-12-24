# Bundled application fonts

The bundled DM Sans faces come from Google Fonts commit `e7db6ca603fd4862010383ff17ffd6cc4ffac1c0`, `ofl/dmsans/DMSans[opsz,wght].ttf`. They are static TrueType instances made with fontTools at optical size 14 and weights 400, 500, 600 and 700. See DMSans-OFL.txt.

When regenerating these static faces, remove the variable font's `STAT` table and variation name prefix, then prune unused axis names. Otherwise DirectWrite exposes the family as `DM Sans 14pt`. Keep the typographic family `DM Sans`, give each weight its own full name, unique ID and PostScript name, and set the Bold style bits in both `head` and `OS/2`. Medium and SemiBold use their own legacy families, as in JetBrains Mono. The Windows installer test checks the actual GPUI family lookup at startup.

JetBrains Mono: official stable release v2.304, JetBrains/JetBrainsMono repository commit `cd5227bd1f61dff3bbd6c814ceaf7ffd95e947d9`, `fonts/ttf/`; unmodified Regular, Medium, SemiBold, Bold, Italic, BoldItalic faces. See JetBrainsMono-OFL.txt.

Downloaded 2026-10-23. DM Sans is the UI family; JetBrains Mono is the monospace family. JetBrains Mono has advance 600/1000 em, giving 7.5 pixels at the terminal's 12.5 pixel font size. Platform glyph fallback remains available for characters absent from these fonts.
