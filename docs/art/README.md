# Updating the illustrations

The [banner](source/dispatch.svg), [browser route](source/browser.svg), [native receipt](source/native.svg), [agent watch](source/watch.svg), [rules](source/rules.svg) and [team board](source/team-board.svg) are editable SVGs. Open a source in Inkscape or a text editor. The copies one directory above `source/` outline the text so the same drawing works on GitHub without a web font, script or network request.

For matching type, install the static versions of Space Grotesk Bold, DM Sans Regular and Bold, DM Mono Regular and Caveat Bold. These families are available from [Google Fonts](https://fonts.google.com/). No font files are bundled. Inkscape 1.4 was used for the first exports and 1.2 for the watch, rules and team board. From the repository root:

```sh
for name in dispatch browser native watch rules team-board; do
  inkscape "docs/art/source/$name.svg" --export-text-to-path --export-plain-svg \
    --export-filename="docs/art/$name.svg"
done
```

Check the outlines against the source before committing. Inspect the page around 850 px and at phone width. Keep the SVG title and description, README alt text and the [prose walkthrough](../architecture.md) in sync. Do not include real invites, pins, addresses or conversations.
