# Changelog

## Unreleased

### Added

**SVG colours and path assignment**
- SVG import keeps the effective stroke and fill colour of every path: presentation attributes,
  the `style` attribute, colours inherited from groups (and `use`/`symbol`), `currentColor`,
  opacity, stroke width, and hex, `rgb()`/`hsl()` and common named colours, all normalised to
  `#RRGGBB`. Each distinct visible colour becomes its own object (`logo #FF0000`) so multicolour
  artwork stays grouped; a single-colour or colourless SVG imports as one object exactly as
  before. The colour is kept as optional `path_paint` metadata on the vector object, survives
  save and reopen, and is never read by the planner or G-code.
- A colour group starts on the operation whose colour it exactly is: **Cut** `#FF4D4D`,
  **Score** `#4D8DFF` or **Engrave** `#3DDC84` (Fill). Any other colour, including a merely
  similar one, stays on the non-destructive **Score** layer; nothing is mapped by nearest colour
  or hue. The original SVG colour is still shown separately in the Objects panel.
- Path selection is a mode, for picking individual vector paths: enter it with **Paths** in the
  tool strip, **Select paths** in Properties, or by Alt+clicking a path. In the mode a plain click
  picks a path, Shift/Ctrl adds or removes (the usual additive keys), picked paths are cyan, and
  Esc, V or **Done** returns to object selection. **Select connected** adds every path whose ends
  touch, directly or through other paths (0.05 mm tolerance, colour ignored), and the picked
  paths move between **Cut**, **Score** and **Engrave** (the Fill layer) as one undo step. The
  Assign button on a layer moves picked paths too. Geometry is moved unchanged, never rebuilt;
  a partial move splits the object and a whole move changes its layer. A click is hit-tested in
  world millimetres with a zoom-scaled tolerance, so it works at any useful zoom, on transformed
  objects, and never on locked ones. See docs/import.md and docs/canvas-interactions.md.

**Send to Laser**
- Send to Laser from the toolbar: MakerLaser runs the existing Rust `prepare_job`, then shows a
  pairing panel with the job name, size, a QR code and a manually selectable private LAN address.
  The phone URL is `http://<selected-ip>:39271/#token=<token>`, with the token in the fragment so it
  is not sent in the HTTP request line.
- The phone remote is served by MakerLaser itself on the same local origin as the Phase 2 API.
  It is embedded in the application, works without internet access, has a strict CSP and no CORS,
  and keeps API authentication. It shows status, machine state, position and job state; jogs with
  fixed 0.1, 1, 10 and 50 mm steps; frames; starts only after an explicit confirmation; and keeps a
  large STOP available while running. A `401` after a replacement job shows the new-QR-code message
  and disables control.
- Private LAN address selection is conservative: normal 10/8, 172.16/12 and 192.168/16 addresses
  are preferred, APIPA is only a fallback, and identifiable virtual/VPN/container adapters,
  loopback and public addresses are ignored. Multiple candidates require a user choice.
- Phone remote: **Unlock machine** in a Machine recovery card, for the Alarm lock that a STOP can
  leave behind. It calls the authenticated `POST /api/unlock` route, which sends `$X` through the
  desktop's existing controller connection and reads the state back. The page reports
  `unlocked`, `not_ready` (for example Hold) or `sent` (unconfirmed), never claims readiness from
  the HTTP response alone, and keeps Jog, Frame and Start disabled while the machine reports
  Alarm. Unlock never restarts the stopped job or switches the laser on.
- Phone remote: **Frame with laser on**, using the desktop's own framing power (0.1 to 5 %, paired
  into the Send session). The phone sends only `{"laser":true}`; the backend applies the existing
  `frame_laser_s` limit and `laser_frame_program`, so the phone can never choose a power or send
  arbitrary G-code. The option is off on every load, is never persisted, shows the paired power,
  and asks for confirmation before firing. Normal Frame stays laser-off.

**Drawing and text**
- Rectangle, ellipse, polygon, star and text tools: drag or click on the canvas, type exact sizes
  and press Tab between the boxes, with no pop-up dialogs. Text is typed straight onto the canvas.
  The keys R, E, P, S and T pick the tools. See docs/shapes-and-text.md.
- Text and shapes stay editable: double-click, press Enter or F2, or use the boxes in the Properties
  panel. What they were made from is saved with the project.
- 35 built-in fonts and a grouped font list; more of the fonts installed on the computer are
  found, and text waits for a font to load before it is drawn. See docs/fonts.md.
- Shape tools (a tab in the right-hand panel): Union, Subtract, Intersect and Exclude of closed shapes; Offset
  outward or inward with sharp or round corners (holes move the other way); and a circular array.
  Each is one undo step and reports under its buttons, with no pop-up windows. See docs/user-guide.md.
- Shape tools: a "Subtract from" list chooses which shape the others are cut out of, Offset can make a
  border (a frame with the middle empty) instead of a whole shape, and the panel is laid out to fit the
  narrow Properties column.
- Shape tools: Fillet and Chamfer round or cut off the corners of the selected shapes: a size, which corners (all,
  outside or inside) and a minimum bend so smooth curves are left alone. One undo step, and the result is a plain
  outline. See docs/user-guide.md.
- Shape tools: an "Original shapes" setting in each of Combine, Offset and Fillet / Chamfer. Combine and Fillet / Chamfer
  start by replacing the shapes they are made from (the result keeps their name, layer and position in the list); Offset
  starts by keeping its original, because its point is a new line round it. Each can hide or leave the originals instead.
  The two "Keep the original" ticks are gone.
- Shape tools: Offset has a "Put the result on layer" choice, so a cut line round an engraving can go straight onto a Cut layer.
  It starts on "Same layer as the original", which is what Offset did before.
- Shape tools: pressing Outward or Inward again on a Border only frame steps on to the next frame, measured from the shape it came from, so three Outward clicks give three frames one outside the other.
- Ctrl (Cmd on a Mac) now works like Shift for adding to the selection: clicking on the canvas, clicking in
  the Objects list, and box select.
- The right-hand panel has tabs: Properties (the selection, objects, layers and material library), Shape tools and Trace. The toolbar buttons Shape tools… and Trace… switch to their tabs, a tab keeps its settings while another is showing, and the tab bar stays in view as the panel scrolls.

- Node editing: select one outline and press N (or Edit nodes in Properties, the Nodes tool, or double-click it) to see its points. Click or drag a box to pick nodes, drag or use the arrow keys to move them, type an exact X and Y, double-click a line to add a node and press Delete to take nodes out. Each is one undo step. Text and shapes stay text and shapes until Convert to outlines. Picked nodes show handles you can drag to bend a line into a curve, with Corner, Smooth and Symmetric node types and Curve and Straight buttons. Convert to outlines turns a circle or ellipse into 4 or 8 curve nodes and rounded corners into curves.
- Fit curves: any outline that is not text or a shape (an import, a trace, converted text, the result of a shape tool) can be replaced by a few curve nodes that follow it to within a distance you choose. Corners stay corners, straight sides stay straight, and it is one undo step. Outlines too big to edit as nodes can be fitted too. See docs/canvas-interactions.md.
- Dragged nodes snap onto nearby nodes and corners, of the same outline or of other objects, so outlines meet exactly. A green square shows where the node will land. Alt while dragging moves freely, and a box in the Nodes section of Properties turns snapping off and on. See docs/canvas-interactions.md. The outlines are saved with their nodes (docs/project-format.md). See docs/canvas-interactions.md.
**Import**
- SVG `<use>` and `<symbol>`, and DXF `INSERT` (blocks, scaled, rotated, in arrays and nested), are
  placed instead of being skipped. Copies are capped so a damaged file cannot fill the computer.
  See docs/import.md.
- Trace a picture: select a PNG, JPG or BMP and open Trace… in the toolbar for outlines you can cut, score or
  fill, with a live preview, Threshold, Invert, Smoothing, Ignore specks and Simplify. It is a tab in the right-hand panel, like Shape tools, and its preview can be zoomed and moved to check small areas. See docs/import.md.

**Laser settings and placement**
- Overscan for fill and image layers: a laser-off run-up and run-out so each scan line is burned at
  full speed. Sent as `M4 S0` + `G1`, never `M5` + `G0`. See docs/overscan.md.
- A fill outline pass that traces the edge of filled shapes once after the fill, and ramped power on
  score lines so the ends do not burn darker. Both are off by default. Ramping needs GRBL laser
  mode (`$32=1`) and warns when you generate. See docs/fill-and-ramp.md.
- Start From (absolute, current position, user origin) and Job Origin. See docs/start-from.md.
- Frame with the laser on at low power, so the outline can be seen on the material. Off by default
  and off again every time MakerLaser starts. See docs/framing.md.
- Material presets remember overscan (Fill and Image), the outline pass (Fill) and the power ramp
  (Score). Applying a preset sets them, the Layers panel shows them next to "Preset in use", and they
  are saved in material library files. Older presets and files are unchanged and leave those settings
  alone. See docs/config-formats.md.
- Material presets also remember the tab width and spacing (Cut layers) and the Threshold and Sharpen (Image layers). Saving a preset from a layer stores them (0 and off included), applying one sets them, and the Layers panel shows them next to "Preset in use". Older presets and files leave those settings alone. See docs/config-formats.md.
- Image layers: a Threshold (the grey level where a pixel turns black or white) and a Sharpen setting,
  both applied before dithering, in the live preview and in the engraving. Old projects load with 128
  and off. See docs/user-guide.md.
- Material test grid (speed x power), auto-arrange, and run order control (engrave, score, then cut,
  or your own order).
- Path planning (Layers panel): three tick boxes for how the head moves inside a layer. Filled objects can be burned nearest first (on in new projects, off in older ones), each part can be cut as a whole before the next (its holes, then its outline), and lines that lie on top of each other can be cut once, such as the shared edge of two parts that touch. The last two are off to start with. See docs/user-guide.md.

**Machine**
- Console command box: send `$$`, `$32=1` and other typed commands and see the reply. No laser-on,
  no `$RST`, no real-time characters, and only when no job is running. See docs/console.md.
- Machine connection settings for USB serial, WebSocket and Telnet (FluidNC). See docs/connection.md.
- Network connections: a machine set to WebSocket or Telnet now connects over Wi-Fi (FluidNC), with
  jogging, framing, jobs, Pause, Resume and STOP working as they do over USB. A link that goes quiet is
  checked with a status request, and a job stops with an error if the controller stops answering.
- Send to Laser: `prepare_job` snapshots the validated generated job, and an authenticated HTTP API on
  the local network (port 39271) exposes only that job for status, jog, frame, start and stop. The token
  is held in the backend, rotates on each successful preparation, and no G-code, files or arbitrary
  commands are exposed. The future phone page will be served by MakerLaser on the same local origin, so
  no cross-origin access (CORS) is enabled; the token is still required. See docs/api.md.
- Machine and material catalogues; config import and export. See docs/catalog.md.
- A closer time estimate: the Machine window has Rapid speed, Acceleration and Junction deviation (GRBL `$110` and `$111`, `$120` and `$121`, `$11`), with a Read from machine button. The estimate follows how GRBL speeds up, slows for corners and looks ahead, instead of dividing each move by its feed rate, and the pre-flight dialog says how much of the time the laser is off. A machine with no acceleration set is estimated as before. See docs/user-guide.md.
- Cut tabs: a Cut layer has Tab width and Tab spacing (both in the Layers panel). Each outline is cut with small tabs left uncut, evenly spaced, kept off sharp corners and at most a quarter of the outline in all, so the part stays in the sheet until it is broken free. Holes get none, tabs are made after Kerf and after shared lines are cut once, and the job report says how many were left. Off to start with. See docs/user-guide.md.

**Interface**
- Measure tool with snapping. See docs/measure.md.
- Toolpath preview: laser-off moves are drawn faintly, and a Travel tick box hides them. See
  docs/preview.md.
- Resizable console and right-hand panel; an "unsaved changes" prompt when closing.
- Layers panel: a colour box, a Lock artwork tick box (locks every object on the layer), and a handle to
  drag a layer to a new place in the list. See docs/user-guide.md.

**Documentation and tooling**
- A user guide and a documentation index (docs/README.md); VERIFICATION.md now records what has been
  tried on a real laser; README, SAFETY, INSTALL, CONTRIBUTING, the architecture, API, project
  format and roadmap documents brought up to date.
- `scripts/check-docs.mjs` checks that the documents still match the code (links, file names, the
  command table, version numbers); `scripts/font-licenses.mjs` lists the licence of each built-in font.

### Changed
- Built-in starting points for 3 mm MDF: the `3mm MDF - Cut` starter preset and newly created Cut layers are 200 mm/min at 100 % power with 2 passes (tested on a TwoTrees TTS-55 Pro diode laser). Score, Fill and Image defaults are unchanged, and saved layers keep their own stored values.
- Front-end toolchain upgraded to Vite 7 and Vitest 4.
- CI: actions updated to Node 24 versions, runners pinned to ubuntu-24.04, CI runs on pushes to every
  branch, and the Rust format check is enforced.
- Pause is refused when no job is running (use STOP to end a frame).

### Fixed
- Choosing the generic serif or monospace font drew sans-serif.
- Shape tools: pressing Outward again on a Border only frame treated the frame's hole as a shape to move, so it also made a band inside the original shape (and more with every click). Each click now makes the next band measured from the shape the frame came from.
- Shape tools: offsetting a shape with Sharp corners, one way and then back the other (an ellipse Inward once and then Outward a few times, say), could throw out a spike hundreds of millimetres long. Clipper2 leaves edges 0.01 mm long in its results, and the next pointed offset mishandled them; each shape is now tidied before it is offset. Round corners were never affected.
- Normal laser-off Frame now runs as a streamed frame program and waits for the controller to report Idle, like laser-on Frame and jobs do. The old direct frame command returned once the moves were queued, so FluidNC could still be in Run when MakerLaser treated the frame as finished. Every frame program now ends with M5, and a laser-off frame contains no M3/M4.
- A status query now drops buffered controller reports before asking for a new one. An old Run or unknown state can no longer be replayed once per poll after the machine has finished. Frame and status lifecycle debug logging was added for the remaining FluidNC hardware diagnosis.

## 0.1.0

First source release. Consolidates and corrects the earlier prototype packages.

### Added
- Workspace canvas: pan, zoom, grid, bed, origin axes, box select, multi-select, transform
  handles, numeric X/Y/W/H, rotate 90, undo/redo with coalescing, keyboard shortcuts,
  native drag-and-drop import.
- SVG, DXF and raster image import (see README for supported elements).
- Clipper2-backed boolean operations, offsetting and kerf compensation.
- Raster pipeline with four dithering algorithms and a live preview; rotated and mirrored
  images engrave correctly.
- Nesting-aware CAM ordering, travel reduction, serpentine fill, bidirectional raster.
- GRBL 1.1 controller with character-counting streaming, real-time pause/resume/stop,
  state checks, alarm/error decoding; offline simulator.
- Toolpath preview overlay with replay, cut-order numbers and out-of-bed highlighting.
- `.mlp` project format with atomic saves; material library CRUD and import/export.
- Pre-flight confirmation, stale-preview lock, connection and single-job enforcement.
- Verification scripts, CI and release workflows, Windows build script.

### Fixed relative to the earlier prototype
- **Workspace Y axis** is now converted to machine coordinates (jobs were mirrored top to bottom).
- **Default TTS-55 Pro bed** corrected from 400 × 400 to 300 × 300 mm (manufacturer figure).
- Optimising travel could cut an outer boundary before the holes inside it.
- Multiple passes repeated each path instead of the whole job.
- SVG transform lists applied in the wrong order; `Z` followed by a number looped forever.
- DXF units (`$INSUNITS`) were ignored; SPLINE and ELLIPSE were unsupported; loose segments
  were not joined into closed loops.
- Raster: run end points were off by one, bidirectional scanning did not reverse, rotated
  images were distorted, transparent PNGs burned as black.
- GRBL: long moves timed out, partial lines were lost on read timeouts, jobs reported
  completion before motion finished, status parsing replaced a real zero position.
- Imports were not assigned to a layer; Frame on an empty project framed the whole bed.
- Blocking commands ran on the UI thread; Windows build lacked `icon.ico`; duplicated images
  lost their pixel data; `.mlp` saves were not atomic.
- Frontend: rotation was not persisted, path aliases were not resolved by the bundler,
  panning conflicted with selection, undo history copied all geometry on every edit.
