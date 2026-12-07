# User guide

From an empty window to a finished job. Each step names the document with the details.

**First, read [`../SAFETY.md`](../SAFETY.md).** Try everything below with the **Simulator** first,
and the first real burns on scrap.

## 1. The window

| Where | What is there |
|---|---|
| Top bar | **New, Open, Save, Save as**, **Import**, **Undo, Redo, Duplicate, Delete**, **Fit**, **Arrange…**, **Shape tools…**, **Trace…**, **Test grid…**, **Machine…**, the project name, and on the right **Preview**, **Travel** and **Generate & Preview** |
| Left strip (Tools) | **Select**, **Measure**, the drawing tools (**Rectangle, Ellipse, Polygon, Star, Text**) and **Import** |
| Middle | The canvas: the machine bed, the grid, your artwork. Mouse wheel zooms, middle-drag pans |
| Right panels | Three tabs along the top. **Properties** (position, size, and the settings of the selected shape or text, then **Layers** and the **Material library**), **Shape tools** and **Trace**. Drag the thin line beside them to resize; double-click it to reset |
| Bottom | The machine console: **Connection**, **Move**, **Job** and **Replay**, with a **Console** tab and a **G-code** tab. Drag its top edge to resize |

Everything is in millimetres unless the project is set to inches (Machine…). The origin of the
canvas is the top-left of the bed, and Y counts downwards, like the picture on the screen.
All mouse and key actions are in [canvas-interactions.md](canvas-interactions.md).

## 2. Choose your machine

Click **Machine…**. Pick your laser from the catalogue (19 machines, see [catalog.md](catalog.md))
or type its bed size, origin corner, maximum feed and S value by hand and press **Save as preset**.
**Check the numbers against your machine.** The bed size drives the "outside the bed" check and the
origin decides which way the job is mirrored. The same window has **Job placement** (step 8) and
**Connection** ([connection.md](connection.md)).

**Speeds for the time estimate.** The same window has **Rapid speed**, **Acceleration** and **Junction deviation** (GRBL's `$110` and `$111`, `$120` and `$121`, and `$11`). They are used only for the estimated time shown before a job starts. A real machine speeds up and slows down, and slows for every corner, so a job of many short moves (a fast fill, small shapes, text) takes longer than its feed rate alone says. With the three set, the estimate follows how GRBL plans the moves; with **Acceleration** left at 0 it ignores acceleration, as it always did. Connect to the machine and press **Read from machine** to fill them in from `$$`, or type them. The Two Trees TTS-55 Pro preset has the values one such machine reported (30000 mm/min and 2500 mm/s²): check yours. The pre-flight dialog says which kind of estimate it is and how much of the time the laser is off. It is a model, not a measurement: time a real job and compare.

## 3. Bring in artwork

* **Import** (button, **Ctrl+I**, or drag a file onto the window): SVG, DXF, PNG, JPG, BMP. Anything
  that could not be imported is listed in a notice. What each format supports is in
  [import.md](import.md).
* **Draw a shape:** press **R** (rectangle), **E** (ellipse), **P** (polygon) or **S** (star), then
  drag on the canvas, or just click. A small editor opens beside the shape: type a width, press
  **Tab**, type a height, press **Enter**. Hold **Shift** while dragging for a square or a circle.
* **Add text:** press **T**, click where it should go, and type. Choose the font, size, bold,
  italic and alignment in the same box. 35 fonts are built in ([fonts.md](fonts.md)).
* **Change it later:** double-click a shape or text, or select it and use the boxes in the
  **Properties** panel ([shapes-and-text.md](shapes-and-text.md)).
* **Measure** with **M** ([measure.md](measure.md)). **Arrange…** aligns, spaces and repeats the
  selection. **Test grid…** adds a speed × power grid for trying a new material.

**Edit nodes.** Select one outline (imported artwork, a trace, the result of a shape tool) and press **N**, or **Edit nodes** in **Properties**, or double-click it: its points appear as small squares. Click or drag a box to pick them (Shift or Ctrl adds), drag to move them, use the arrow keys to nudge them (1 mm, Shift 10 mm), type an exact position in the **X** and **Y** boxes, double-click a line to add a node, **Delete** to take picked nodes out, **Esc** or **V** to finish. Every change is one **Ctrl+Z** step. A picked node shows its handles: drag the end of one to bend the line into a curve, set the node to **Corner**, **Smooth** or **Symmetric**, or use **Curve** and **Straight** for the line between two picked nodes. Pick a node to see its handles. A circle, an ellipse or a rectangle with rounded corners becomes a few curve nodes when you press **Convert to outlines**. An imported drawing, a traced picture, text you have converted and the result of a shape tool are made of very many short straight pieces: press **Fit curves** in **Properties** to replace them with a few curve nodes that follow the outline to within the distance in the **Within** box (0.05 mm to start). Corners stay corners and straight sides stay straight. A traced picture needs a bigger distance than its pixels, often 0.2 mm or more. When you drag a node close to another node or corner, of the same outline or of another object, it jumps onto it so the two meet exactly, and a green square shows where. Hold **Alt** while dragging to move freely, or untick **Snap to nodes and corners** in **Properties** to turn snapping off. Text and shapes stay text and shapes, with their size and font boxes, until you press **Convert to outlines** in **Properties**; after that they are ordinary outlines. All keys and mouse actions are in [canvas-interactions.md](canvas-interactions.md).
Move, resize and rotate with the mouse or by typing numbers in **Properties**. **Ctrl+Z** undoes.

**Combine, offset and repeat.** Select the shapes (Shift-click or Ctrl-click adds to the selection), then click **Shape tools…** in the toolbar, or the **Shape tools** tab at the top of the right-hand panel. The tab stays as it is while you change the selection, and keeps its settings while you look at another tab.
Each action works on the selection, is one **Ctrl+Z** step, and reports under the buttons.

* **Original shapes** is a setting in each of Combine, Offset and Fillet / Chamfer (just above its buttons) that decides
  what happens to the shapes a result is made from. **Replace them with the result** puts the result in their place, with
  the same name, layer and position in the Objects list, and **Ctrl+Z** brings them back: it is where **Combine** and
  **Fillet / Chamfer** start. **Leave them as they are** keeps them where they are and adds the result as a new shape
  on top: it is where **Offset** starts, because its point is a new line round the original (a cut line round an
  engraving, a border, a clearance). **Hide them** keeps them, hidden (the eye in the Objects list shows them again).
  Replace names the result as the original was; Hide and Leave call it for what was done, like "Square (rounded
  3 mm)" or "Square (offset +2 mm)". A locked shape, or one with open lines, is never replaced or hidden. The result stays
  selected, so you can go straight on to the next tool.
* **Union, Subtract, Intersect, Exclude** combine two or more closed shapes (rectangles, ellipses, text,
  closed paths) into one new shape (by default in place of them: see **Original shapes**). Pictures, locked shapes and open lines are
  refused, and the message names them. The new shape goes on the layer of the base shape. Under **Subtract from**
  you choose the base shape: **Subtract** cuts all the other selected shapes out of it. It starts as the
  shape furthest back (the lowest in the Objects list). A combined
  shape is a plain outline, so it can no longer be edited as a rectangle or as text. Results are
  snapped to a 0.01 mm grid.
* **Offset** (**Outward** or **Inward**) makes a new outline the distance you type away from every selected closed shape, on the same layer to start with. Holes move the other way, so a ring stays a ring, and a
  shape that is shrunk away leaves nothing. **Corners** Sharp keeps the points (a very sharp point is
  cut off flat), Round rounds them. **Original shapes** (just above the buttons) says what happens to the original: Offset leaves it where it is to start with, since the usual use is a cut line, border or clearance round it. **Put the result on layer** (above the buttons) sends the new outline to another layer instead, for example a Cut layer round an engraving on a Fill layer; it starts on **Same layer as the original**, and the message under the buttons says which layer the result went on. Engraving fills the
  whole of a shape, so an offset shape engraved on its own also fills its middle: set **Result** to
  **Border only** to get a frame instead (the band between the old outline and the new one, with the middle
  empty). Use it for borders, inlays and clearances. Press **Outward** or **Inward** again on the frame to step on to the next band, measured from the shape the frame was made from: three **Outward** clicks give three frames one outside the other, and **Inward** steps back towards the shape and then on inside it. With **Original shapes** on Replace each click swaps the frame for the next band; with Leave or Hide the earlier frames stay. The frame is remembered until it is moved or edited or the program is closed; after that it is treated as an ordinary shape again. It is separate from the **Kerf** setting of a Cut layer, which is
  applied when the job is generated.
* **Fillet and chamfer** round or cut off the corners of every selected closed shape, on the same layer.
  **Size** is a fillet's radius, or how far a chamfer cuts along each of the two edges. **Which corners**
  picks all of them, only the ones sticking out, or only the notches (inside corners); holes are worked out
  from which outline is inside which, so a hole drawn the same way round as its outline still counts as a
  hole. **Skip bends gentler than** (30° to start with) is how sharp a bend must be to count as a corner: a
  square corner turns the outline by 90°, a point on a smooth curve by a few degrees, so circles and rounded
  shapes are left alone. The line under the settings says how many corners they find. Where the edges
  next to a corner are too short for the size you typed, that corner is made smaller rather than overlapping
  its neighbour, and the message says how many. The result is a plain outline (a rectangle loses its
  **Radius** box, so to round a rectangle and keep it editable use that box instead); **Original shapes** (just above the buttons) says what happens to the shape it was made from: it is replaced to start with. A large size can run into a nearby part of the same shape: look at the result.
* **Circular array** repeats the selection round a centre point: **Pieces** (the original included),
  **Angle** (360 is a full circle; less runs from the first piece to the last), **Centre X** and **Y**
  (the middle of the bed to start with) and **Turn the copies**. The copies go clockwise. The line under
  the settings says what it will make and warns if the pattern leaves the bed. For rows and columns use
  **Arrange…**.

## 4. Layers and materials

Every object belongs to one layer, and the layer says what the laser does with it:

| Layer | The laser | Its extra settings |
|---|---|---|
| **Cut** | Follows the outline, through the material | **Kerf** (width of the cut, to compensate for), **Tab width** and **Tab spacing** (small tabs of uncut line that hold a part in the sheet) |
| **Score** | Follows the outline lightly (fold lines, marking) | **Ramp** (power rises and falls at the ends of each line, [fill-and-ramp.md](fill-and-ramp.md)) |
| **Fill** | Fills closed shapes with parallel lines | **Spacing**, **Angle**, **Cross-hatch**, **Overscan** ([overscan.md](overscan.md)), **Outline** ([fill-and-ramp.md](fill-and-ramp.md)) |
| **Image** | Engraves pictures as dots | **Resolution**, **Dither**, **Scan** direction, **Bidirectional**, **Overscan**, **Brightness, Contrast, Gamma, Sharpen, Threshold, Invert** |

Every layer also has **Speed**, **Power**, **Passes** (the whole job repeats) and **Air assist**.
**Colour, lock and order.** Each layer has a **Colour** box (the colour of its dot in the layer list
and the Objects panel) and a **Lock artwork** tick box. Lock ticks the **Locked** box (in Properties)
of every object that is on the layer now; objects you add to the layer later are not locked until you
tick it again. Drag the **≡** handle at the top of a layer to move it in the list: in your
own order a layer can go anywhere, and in the automatic order only layers of the same type swap
places. The arrows still work.

**Imported SVG colours.** An imported SVG becomes one object per visible colour, each named with its colour. When a colour is exactly an operation colour - **Cut** `#FF4D4D`, **Score** `#4D8DFF` or **Engrave (Fill)** `#3DDC84`, the colours of the default layers - that group starts on that operation's layer. Any other colour starts on **Score**, the non-destructive layer: MakerLaser does not guess an operation from a colour that is merely similar. The original SVG colour stays shown next to the object in the Objects panel whatever layer it is on. To work on part of a group, press **Paths** in the tool strip (or Alt+click a path): click paths on the picture, Shift or Ctrl adds, then use **Move to Cut / Score / Engrave** or **Select connected** in Properties; **Esc** or **Done** finishes.

**Image layers.** **Threshold** (0 to 255, 128 is the middle) is the grey level where a pixel turns
black (burned) or white; with the dither set to Threshold it is a plain cut-off. **Sharpen** (0 to
100, 0 is off) brings out edges after brightness, contrast and gamma. Neither changes your picture
file. The small preview in the Layers panel is made at a lower resolution than the real engraving, so
judge sharpening on a scrap test.

Select objects and press **Assign** on a layer to move them to it (with paths picked in path mode, it moves only those paths). Each layer has a list of
**material presets** that fill in speed, power and passes. They are conservative starting points,
not tuned values: **test on scrap**. The **Material library** panel creates, edits, imports and
exports presets. A preset made with **Save these settings as a preset** also remembers what the layer type adds to speed, power and passes: **Overscan** (Fill and Image), **Outline** (Fill), **Ramp** (Score), **Tab width** and **Tab spacing** (Cut), and **Threshold** and **Sharpen** (Image). Applying it sets them too, and the line under the preset list says what the preset sets. The built-in starter presets set none of them, because the right tab width depends on the material: set it on a Cut layer and save a preset.

Engraving normally runs before cutting, so a cut-out piece cannot move before it is engraved. The
Layers panel lets you choose your own order instead, and then warns if something runs after a cut.

**Path planning.** Under the run-order choice, three tick boxes decide how the head moves *inside* a layer (the order of the layers is still the run order above). **Burn filled objects nearest first** burns many separate filled objects in an order that keeps the laser-off moves short, instead of the order they were drawn in. It is on in new projects, and a project saved before it existed keeps its old order until you tick it. **Finish each part before the next** cuts a part's holes, then its outline, and then goes on to the next part, instead of every hole on the sheet first. A part is an outline with everything inside it, and every hole is still cut before the outline round it. **Cut lines that lie on top of each other once** skips a line that has already been cut, such as the shared edge of two parts that touch, or a shape drawn twice: the part that comes first keeps the line, and the other is cut from where it meets it, as an open line. Lines whose ends are within 0.01 mm of each other count as the same. It is not applied to a Cut layer that has **Kerf** set (kerf moves every outline), and a Score layer with **Ramp** ramps each piece that is left. The last two are off to start with. Press **Generate & Preview** again after changing one: the job report says how much cutting was left out, and the **Travel** tick box shows the laser-off moves so you can compare. Ordering saves little time on a fast machine unless there are very many small filled objects; leaving out a shared line saves real cutting time and stops the edge being burned twice.

**Tabs.** A Cut layer can leave small **tabs** in each outline, so a part stays attached to the sheet until you break it free by hand, instead of dropping or shifting before the job has finished. Set **Tab width** (0 is off) and **Tab spacing** on the Cut layer. Each outline gets about one tab for every spacing of its length, at least two if they fit, spread evenly and moved a little to keep them off sharp corners. All the tabs on an outline together are at most a quarter of it, and an outline too small for even one tab is cut whole (the job report says so). Holes get no tabs, because what falls out of a hole is waste, and Score, Fill and Image layers ignore the setting. Tabs are made last: after **Kerf**, and after shared lines are cut once (a part left open by that is not given tabs). The preview shows every gap as a break in the red line, with a faint dashed hop across it, and the job report says how many tabs were left. Because each stretch between two tabs is its own path, each gets its own number in the preview. Use a width of about 1 to 2 mm for thin wood or card and a cutter or a knife to free the part, and test on scrap, because a tab that is too thin breaks and one that is too wide is hard to break. Tabs are off to start with.
**For text:** Fill (the letters filled in) is usually what you want. Score or Cut traces both edges
of every stroke, which makes thin fonts come out as double lines.

## 5. Preview the job

Press **Generate & Preview** (**Ctrl+Enter**). MakerLaser plans the job, checks it, and draws it
over your artwork: red cuts, blue scores, green fills, purple engraving, and faint grey dashes for
the laser's moves with the beam off. **Preview** shows or hides the drawing; **Travel** shows or
hides the grey dashes. The **Replay** slider draws only part of the job so you can follow the
order. More in [preview.md](preview.md).

The report lists anything that will not run (an object on no layer, an image on a vector layer,
...) and the safety warnings. **A job that reaches outside the bed is refused.**
If you change anything afterwards, **Start** is disabled until you generate again.

## 6. Connect

In the console's **Connection** block, tick **Simulator** to try without hardware, or choose the
laser's port and press **Connect**. With a real machine, type `$$` in the command box on the
**Console** tab to read its settings ([console.md](console.md)). Check that `$32` is 1 (laser mode).

**Move** has the jog arrows, **Home**, **Unlock** (after an alarm) and **Set origin here**. Jog the
head to the corner you want as zero and press **Set origin here**.

## 7. Frame

**Frame** traces the outline of the job so you can see where it will land. With the laser off you
watch the head. **Frame with laser on** fires the laser at a very low power so the outline shows on
the material. It is off every time MakerLaser starts ([framing.md](framing.md)).

## 8. Where the job runs

By default the job runs where you see it, measured from the machine's origin corner. In
**Machine… > Job placement**, **Current position** and **User origin** place the job around the
head instead. Always Frame first, because MakerLaser cannot check the bed from where the head is
([start-from.md](start-from.md)).

## 9. Run

Press **Start…**. A pre-flight dialog shows the job summary and, for a real machine, asks you to
confirm. Then watch the progress. **Pause** and **Resume** hold the job. **STOP** halts everything
at once and switches the laser off. Stay with the machine until the job ends.

## 10. Send to Laser (phone remote)

Generate and preview the job first. **Send to Laser…** in the toolbar then runs the same Rust
preparation and safety checks as the desktop, and opens a pairing panel with the job name, size,
a QR code and the URL. The phone must be on the same Wi-Fi. If MakerLaser finds more than one
private LAN address, choose the one the phone can reach.

Scan the QR code on the phone. The page shows the prepared job and machine state; the large
arrows jog at the chosen step, **Frame** traces the job, **Start** asks for confirmation, and
the red **STOP** is always available while a job is running. The phone never talks to FluidNC:
MakerLaser Desktop remains the only machine connection. Running Send to Laser again creates a new
session and the old phone page stops working; scan the new QR code.

After **STOP**, the controller can stay locked in **Alarm**. The phone then highlights **Machine
recovery**: clear whatever caused the alarm and press **Unlock machine**. This sends only the GRBL
unlock command (`$X`). It never restarts the stopped job, moves the head, frames or switches the
laser on. The page reports whether the controller confirmed Idle or only that the command was
sent; wait for **IDLE** before framing or starting again. Jog, Frame and Start stay disabled while
the machine reports Alarm.

To see where the job will land on the material, tick **Frame with laser on** next to Frame. The
phone shows the framing power paired from the desktop (0.1 to 5 %) and cannot change it. The
option is off every time the page is opened and is not remembered; pressing Frame then asks for
confirmation. Even at low power the beam is an eye hazard, so wear your laser glasses and keep the
area clear. Leave it off for ordinary laser-off framing.

## 11. Save

**Save** writes a `.mlp` project (artwork, layers, machine and settings, with the images inside).
**Save G-code…** (a button on the **G-code** tab, once you have generated) writes the previewed
program as plain G-code: it has absolute coordinates and does not include the Start From placement. The project name in the top bar shows a dot when there are
unsaved changes, and closing the window asks before it discards them.

## If something does not work

| Problem | Try |
|---|---|
| Start is disabled | Generate again (an edit made the preview stale), connect, or read the message under the buttons |
| "Outside the bed" | Move or resize the artwork, or check the bed size in **Machine…** |
| The head moves the wrong way | Check the origin corner in **Machine…** with the laser unable to fire ([`../SAFETY.md`](../SAFETY.md)) |
| Burns look weak or strong | Focus, speed, power and the material differ from the preset: test on scrap |
| A shape or text will not open for editing | It is locked, or it is not a shape or text (imported artwork, a trace and the result of a shape tool have **nodes** to edit instead: double-click it or press N) |
| A typed command is refused | The console box does not send laser-on commands, `$RST` or real-time keys ([console.md](console.md)) |
| Something else | [`../INSTALL.md`](../INSTALL.md), "If something fails" |
