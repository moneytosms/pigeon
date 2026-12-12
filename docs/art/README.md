# Updating the illustrations

The [banner](source/dispatch.svg), [browser route](source/browser.svg) and [native receipt](source/native.svg) are editable SVGs. Open a source in Inkscape or a text editor. The copies one directory above `source/` outline the text so the same drawing works on GitHub without a web font, script or network request.

For matching type, install the static versions of Space Grotesk Bold, DM Sans Regular and Bold, DM Mono Regular and Caveat Bold. These families are available from [Google Fonts](https://fonts.google.com/). No font files are bundled. Inkscape 1.4 was used for the current exports. From the repository root:

```sh
for name in dispatch browser native; do
  inkscape "docs/art/source/$name.svg" --export-text-to-path --export-plain-svg \
    --export-filename="docs/art/$name.svg"
done
```

Check the outlines against the source before committing. Inspect the page around 850 px and at phone width. Keep the SVG title and description, README alt text and the [prose walkthrough](../architecture.md) in sync. Do not include real invites, pins, addresses or conversations.
