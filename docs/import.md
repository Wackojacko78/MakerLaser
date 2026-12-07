# Importing artwork

**Import** (the button, **Ctrl+I**, or dragging a file onto the window) takes SVG, DXF and pictures
(PNG, JPG, JPEG, BMP). Anything that could not be imported is listed in the warnings that appear
after the import, so nothing is left out silently.

## SVG

Imported: `line`, `polyline`, `polygon`, `path` (every path command), `rect` (including rounded
corners), `circle` and `ellipse`, inside any number of nested groups with `transform`, plus `use`
and `symbol` (below). Curves are flattened to straight pieces within 0.02 mm. The size comes from the
`width` and `viewBox`; with no size, 96 pixels is taken to be one inch.

Not imported, with a warning: `text` (convert it to paths first), `image`, and anything in `clipPath`,
`mask`, `pattern` or `marker`. Anything with `display: none` is left out.

### Colours

The colour an SVG paints each shape with is kept, so artwork prepared in another program stays
grouped the way it was drawn. Each path records its effective **stroke** and **fill**, resolved the
way SVG resolves them: presentation attributes (`stroke="#f00"`), the `style` attribute
(`style="stroke:#f00; fill:none"`), inheritance from parent groups, `currentColor`, and the
opacity and stroke-width that decide whether a paint is visible at all. Hex colours (3, 4, 6 and
8 digits), `rgb()`/`rgba()`, `hsl()`/`hsla()` and the common named colours are understood, and
equivalent forms are normalised to one `#RRGGBB` value (`red`, `#f00` and `rgb(255,0,0)` are the
same colour). `none` and fully transparent paints are dropped.

Every distinct visible colour becomes its own object after import, named `logo #FF0000` (or
`logo (no colour)` when some geometry had none), so each group can be put on its own layer and
operation. An SVG whose geometry is all one colour, or has none, still imports as one object
exactly as before. A shape with both a visible stroke and a visible fill is imported once, as its
outline; both colours are recorded, and the group colour is the stroke (the outline is the
stroke), then the fill.

**Which operation a group starts on.** A group whose colour is exactly a MakerLaser operation
colour goes on that operation's layer: **Cut** `#FF4D4D`, **Score** `#4D8DFF` or **Engrave**
`#3DDC84` (the Fill layer; the colours of the default layers, matched ignoring upper/lower case).
Any other colour - including one that is merely close - stays on **Score**, the non-destructive
default, because nothing trustworthy says what it should cut. Nothing is mapped by "nearest"
colour or by hue. The object's own SVG colour is always shown in the Objects panel next to its
layer colour, and you can move it to any layer afterwards.

Not supported: CSS `<style>` rules and class selectors, gradient and pattern paints (only the
fallback colour of `url(#id) red` is used), and markers. The colour is import metadata only: it
never sets laser power or speed, and the layer you put the object on decides what the laser does.

### `use` and `symbol`

A `use` draws a copy of the element it points at, wherever `x`, `y` and its own `transform` put it.
That is how a design repeats one shape many times, and how Inkscape clones and Illustrator symbols are
saved. All of these work:

- a `use` that points at a shape, a group, or another `use`;
- both `href="#id"` and the older `xlink:href="#id"`;
- a `use` inside a transformed group (the copy moves with the group);
- shapes in `defs`, which are only drawn through a `use`;
- a `symbol`. If it has a `viewBox` and the `use` gives a `width` and `height`, the symbol is scaled to
  fit, keeping its proportions and centred. With no size on the `use` it is drawn at its own scale.

The order is the one a browser uses: the element's own transform first, then `x` and `y`, then the
`use`'s `transform`, then its parent groups.

Skipped, with a warning: a `use` that points at another file (`other.svg#shape`), at something that is
not in the file, or at itself or at something that leads back to itself. If two elements have the same
`id`, the first is used.

## DXF

Imported: `LINE`, `CIRCLE`, `ARC`, `ELLIPSE`, `LWPOLYLINE` (with bulge arcs), `POLYLINE` with `VERTEX`,
`SPLINE`, and `INSERT` (below). The units come from the file (`$INSUNITS`) and are converted to
millimetres; a file that does not say is taken to be millimetres, with a warning. DXF is Y-up and is
flipped to the workspace's Y-down. Separate lines and arcs whose ends meet are joined into closed
loops, because cutting and kerf compensation need closed outlines. DXF layers are not used:
everything is imported.

Not imported, with a warning: `TEXT`, `MTEXT`, `HATCH`, `DIMENSION`, `ATTRIB` and other entities.

### `INSERT` (blocks)

CAD programs save a repeated part (a bolt hole, a bracket) once as a **block** and then place it with
`INSERT`. MakerLaser now places every copy:

- at the insertion point, with the block's **base point** as the point that lands there;
- with the **scale** (X and Y separately, negative values mirror) and the **rotation**, in that order;
- as an **array** when the insert has columns and rows (`MINSERT`): the grid of copies turns with the
  insert;
- **blocks inside blocks**, to any sensible depth. A block that is scaled up keeps its curves smooth:
  a circle drawn small and inserted at 100 times is flattened as finely as one drawn at full size.

Block names are not case sensitive. Skipped, with a warning: an `INSERT` of a block that is not in the
file, a block that contains itself (directly or through another block), and a scale of zero. A block's
text and attributes are not imported (they get the usual warning).

## Trace a picture

**Trace…** (in the toolbar) turns a picture (PNG, JPG, JPEG or BMP) into outlines, so it can be cut, scored or
engraved as a fill, and combined or offset with Shape tools. Select one picture and open the **Trace** tab of the right-hand panel: a preview shows the outlines over the picture and follows every setting as you change it. Scroll over the preview to zoom (up to 64 times), drag it to move, and double-click it to show all of it again; **1:1** shows one picture pixel for each screen pixel, and when each pixel is two or more screen pixels wide the picture is drawn as sharp squares, so you can check exactly what was traced. **Show the picture under the outlines** hides the picture so the outlines can be seen alone. The tab keeps its settings, and the zoom of the picture you were looking at, while you look at other tabs.

* **Threshold** (0 to 255): greys darker than this are traced. A pixel exactly at the threshold is not. Raise it
  to trace more of the picture, lower it to trace less. **Invert** traces the light parts instead, for a light
  logo on a dark background. A transparent background counts as white, so it is never traced.
* **Smoothing** (0 to 10): blurs the picture a little before it is traced, which rounds corners and takes the
  steps out of a small or low-resolution picture. It is measured in the picture's own pixels, so a small picture
  is smoothed more than a big one. 0 is none.
* **Ignore specks** (mm²): outlines that enclose less than this area are left out, and so are holes that small.
  **Simplify** (mm): takes points off the outlines while keeping them within this distance of the traced line.

**Make outlines** adds the outlines as one new object, on the layer you choose (a Score layer to start with: it
marks without cutting through). The object lies exactly over the picture, with the same size, position and
rotation, and is one **Ctrl+Z** step. **Afterwards** hides the picture (the default; show it again with the eye
in the Objects list), leaves it, or deletes it. A locked picture is never changed.

The outlines are plain straight-sided paths. Pictures are traced at between 800 and 1,400 pixels along the
longest side (a small picture is enlarged first, a big one shrunk), and one trace makes at most 50,000 outlines
and 300,000 points. A photograph at full detail makes far more than that, so trace line art, logos and
high-contrast pictures, and engrave photographs on an Image layer instead.

## Limits

- **Copies are capped** so a damaged or hostile file cannot fill the computer. One import places at
  most 50,000 `use` copies and 50,000 block copies, nests `use` 24 deep and blocks 16 deep, stops
  expanding `use` once an SVG has 2,000,000 paths, and takes at most 1,000,000 paths from blocks. A
  real design is nowhere near this. When a cap is hit the rest is skipped, with a warning that
  starts "Too many".
- A `symbol` is always fitted the default way (`preserveAspectRatio` is not read), and a `use` with no
  size shows it at its own scale rather than filling the whole picture.
- A nested `<svg>` is treated as a group: its own `x`, `y` and `viewBox` are not applied.
- A DXF `INSERT` with a flipped (negative extrusion) axis is placed without the flip, with a warning.
- Imported artwork is plain outlines. To make shapes and text that stay editable, draw them with the
  tools (docs/shapes-and-text.md).
