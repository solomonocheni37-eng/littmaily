# Fonts (download before Step 1 typography lands — both SIL OFL 1.1)

Place here:
- `Fredoka-SemiBold.ttf`  → display: headings, ranks, celebrations
  https://fonts.google.com/specimen/Fredoka
- `Inter-Regular.ttf`     → body: list, reader, compose
  https://fonts.google.com/specimen/Inter
- `OFL.txt`               → include the license text with redistribution

theme::install_fonts() embeds these via include_bytes! once present.
Until then the scaffold runs on egui's default fonts (graceful, documented).
