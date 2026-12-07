# Canvas interactions

## Mouse

| Input | Action |
|---|---|
| Mouse wheel | Zoom, centred on the pointer |
| Middle-mouse drag | Pan |
| Left-drag on empty canvas | Rubber-band (box) select; objects the box touches are selected |
| Shift or Ctrl + box | Add to the current selection |
| Click an object | Select it (Shift or Ctrl toggles) |
| Alt + click a path | Pick that one path and enter path mode (Shift or Ctrl also held: add it to the pick, or take it out) |
| Double-click a shape or text | Open its editor (docs/shapes-and-text.md) |
| Double-click other artwork (imported, traced, the result of a shape tool) | Edit its nodes (see Nodes below) |
| Drag a selected object, or the box around several | Move. Every selected object's final position is committed in one undo step |
| Drag a handle | Resize (proportional from corners) |
| Drag the rotate handle | Rotate, snapping within 4° of 45° steps |
| Drop files on the window | Import |
| Drag the line beside the right-hand panels, or the edge of the console | Resize them. Double-click the line to reset. The sizes are remembered |

## Tools

| Key | Tool |
|---|---|
| **V** | Select |
| **M** | Measure (docs/measure.md) |
| **R** | Rectangle |
| **E** | Ellipse |
| **P** | Polygon |
| **S** | Star |
| **T** | Text |
| **N** | Node editing of the selected outline (see Nodes below) |

The same tools are in the Tools strip on the left. Pressing the key of the tool that is already
picked puts it down again. **Esc** (or **V**) leaves a drawing tool without drawing.

With a drawing tool picked:

| Input | Action |
|---|---|
| Drag on the canvas | Draw the shape to the size you drag. A preview and its size follow the pointer |
| Click on the canvas | Place a default-sized shape centred on the click (text starts at the click) |
| Hold **Shift** while dragging | Keep the shape square (a circle, for the ellipse) |

The editor that opens next to a new shape or text:

| Key | Action |
|---|---|
| **Tab** / **Shift+Tab** | Next / previous box (it goes round in a circle) |
| **Enter** | Done (for text, **Ctrl+Enter**, because Enter starts a new line) |
| **Esc** | Done |

## Nodes

Select one outline (imported artwork, a trace, the result of a shape tool) and press **N**, press **Edit nodes (N)** in Properties, press **Nodes** in the Tools strip, or double-click it. Its points are drawn as small squares. Text and shapes stay text and shapes until you press **Convert to outlines** in Properties, which is one undo step. A circle or ellipse becomes 4 curve nodes (8 when it is large) and a rectangle with rounded corners becomes 8, with the corners as curves; a polygon, a star and text become one corner node for each point.

| Input | Action |
|---|---|
| Click a node | Pick it |
| Shift or Ctrl + click a node | Add it to the pick, or take it out |
| Drag a box on empty canvas | Pick the nodes inside it (Shift or Ctrl adds to the pick) |
| Drag a node | Move it. All picked nodes move together. One undo step for the whole drag |
| Drag a node near another node or a corner | It jumps onto it, so outlines meet exactly. The other nodes and corners it can land on are those of this outline and of any other visible object (the ends of open lines count too). A green square shows where it will land. Several picked nodes move together, and the one nearest a target lands on it. Hold **Alt** while dragging to move freely. The **Snap to nodes and corners** box in Properties turns it off and on, and is remembered |
| Arrow keys | Nudge the picked nodes 1 mm (Shift: 10 mm). A burst of keys is one undo step |
| X and Y boxes (Properties) | Type an exact position for the one picked node |
| Double-click a line | Add a node there. The shape does not change |
| Drag the end of a handle (a picked node shows them) | Bend the curve. A smooth node swings its other handle round to match, a symmetric one mirrors it, a corner leaves it alone |
| **Corner**, **Smooth**, **Symmetric** (Properties) | The type of the picked nodes. Smooth and Symmetric make handles where there are none |
| **Curve**, **Straight** (Properties) | Turn the line between two picked neighbouring nodes (or the lines either side of one picked node) into a curve, or back into a straight line. A new curve has its handles on the line, so it does not change shape until you pull a handle |
| **Fit curves** (Properties) | Replaces the many points of an outline (an import, a trace, text you have converted) with a few curve nodes that follow it to within the distance in the **Within** box. Corners stay corners and straight sides stay straight. Works with node editing on or off, and is one undo step. A traced picture needs a distance bigger than its pixels |
| Delete or Backspace | Delete the picked nodes. A closed outline left with two nodes becomes an open line, and the last node of an object cannot be deleted |
| Esc | Clear the pick. Esc again, or **V** or **N**, stops node editing |

While node editing is on, the artwork cannot be moved, resized or picked. Picking another object, a drawing tool or Measure stops it. **Ctrl+Z** and **Ctrl+Y** work as usual. A picked node shows its handles, which bend the lines next to it into curves. The outline the laser follows is always the curves flattened to 0.02 mm, so a curve is cut as a smooth line. Combine, Offset, Fillet and Trace still give straight-sided results without nodes.

## Picking paths

A vector object can hold many paths (an imported SVG colour group, for example). Path selection
is its own mode:

- **Enter it** with **Paths** in the tool strip, **Select paths** in Properties, or by
  **Alt + clicking** a path directly (the shortcut).
- **In path mode, click a path on the picture** to pick it - no modifier needed. Shift or Ctrl
  adds it to the pick or takes it out, as everywhere else. The line under the canvas says what
  to do while the mode is on. Locked objects cannot be picked.
- Picked paths are drawn in cyan. In Properties a picked path shows its SVG colour and these
  actions:
  - **Move to Cut / Score / Engrave** puts the picked paths on that operation's layer. Engrave is
    the Fill layer (vector fill). The geometry is moved unchanged, never rebuilt: when only some
    paths of an object move it is split, the moved paths become an object on the target layer, and
    the rest stays behind. When every path moves, the object itself changes layer. Layers are never
    deleted automatically, so an empty layer stays until you remove it. **One Ctrl+Z** undoes the
    whole move, however many paths or targets it had, and Ctrl+Y redoes it.
  - **Select connected** adds every path whose ends touch the picked one, directly or through
    other paths. Only geometric distance counts (0.05 mm), never colour: two red lines far apart
    are not connected. A closed outline connects at any of its vertices.
- **Leave it** with **Esc**, **V**, the **Done** button, or by selecting a whole object in the
  Objects list. Normal object selection works exactly as before.

The **Assign** button on a layer moves the picked paths too, so a colour group can be sent to an
existing Cut, Score or Fill layer from the Layers panel.

## Keyboard

| Input | Action |
|---|---|
| Arrow keys | Nudge 1 mm (Shift: 10 mm); one undo step per burst |
| Delete | Delete the selection (locked objects are kept) |
| Enter or F2 | Open the editor of the selected shape or text |
| Ctrl+D / Ctrl+Z / Ctrl+Shift+Z or Ctrl+Y | Duplicate / undo / redo |
| Ctrl+S / Ctrl+Shift+S / Ctrl+O / Ctrl+N / Ctrl+I | Save / save as / open / new / import |
| Ctrl+Enter | Generate & Preview |
| Esc | Clear the selection (or leave path selection, a drawing tool or an editor) |

Shortcuts are ignored while a text or number field has focus. The tool keys are also ignored
while a dialog is open and when Ctrl, Alt or Shift is held, so Ctrl+S still saves.

## Implementation notes

* Panning and box-select are handled manually rather than with Konva's `draggable` stage,
  which cannot tell mouse buttons apart and would fight with dragging objects.
* The bed, grid, origin and toolpath overlay do **not** listen to events, so clicks reach the
  stage and empty-space detection works.
* After a drag or transform, Konva reports the node's position, rotation and scale per node.
  They are recomposed into the affine matrix with `compose()` (the inverse of `decompose()`),
  and **all** selected nodes are committed in a single undo step. Skipping the rotation here
  was the cause of rotation being lost in the earlier prototype.
* With a drawing tool picked, objects are not draggable or selectable, so a drag over existing
  artwork starts a new shape instead of moving the old one.
* Double-click is detected on the canvas element itself, not on the drawn shape: Konva only reports
  a double-click when both clicks land on the very same drawn shape, which thin outlines and text
  often miss.
* The toolpath preview draws one canvas path per move kind from typed arrays, because a raster
  job can contain hundreds of thousands of moves.
