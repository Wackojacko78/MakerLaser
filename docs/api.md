# API reference (Tauri commands)

The TypeScript wrappers are in `apps/desktop-ui/src/lib/tauri.ts`; argument names are camelCase
in JS and snake_case in Rust. All commands return an error string on failure.

## Types

The Rust models in `packages/common` are mirrored **by hand** in
`apps/desktop-ui/src/types/domain.ts`, using the serde wire names (snake_case; enums such as
`LayerKind` are `"cut" | "score" | "fill" | "image"`; `ObjectKind` is tagged with `type`).
Change both together. The Rust tests that serialise the models and the TypeScript tests
that build them are the safety net.

`node scripts/check-docs.mjs` compares the commands registered in `apps/rust-core/src/main.rs` with
the table below and reports any that are missing or no longer exist.

## Commands

| Command | Arguments | Returns | Notes |
|---|---|---|---|
| `new_project` | | `ProjectFile` | Default layers, TTS-55 Pro profile |
| `machine_presets` | | `MachineProfile[]` | |
| `sync_project` | `project` | | UI → backend |
| `save_project_as` / `save_project` | `path` / – | path | Atomic; `.mlp` appended if missing |
| `open_project` | `path` | `ProjectFile` | Also loads image assets |
| `project_file_path` | | `string \| null` | |
| `import_artwork` | `path`, `zIndex` | `{ objects, warnings }` (one object per SVG colour group; one for DXF and pictures) | `.svg .dxf .png .jpg .jpeg .bmp` |
| `get_image_data_url` | `assetId` | `string \| null` | For the canvas |
| `raster_preview` | `assetId`, `params`, `maxDim` | PNG data URL | Dithered preview |
| `generate_gcode` | | `GenerateResponse` | Segments, stats, safety, warnings, estimate |
| `save_gcode` | `path` | | Last generated program |
| `prepare_job` | `frameLaserPercent` (optional) | `PreparedJobManifest` | Snapshots the validated generated job for Send to Laser and carries the desktop's remembered framing power (0.1 to 5 %, default 1) into the phone session. Does not start, frame or transmit it |
| `send_pairing` | | `SendPairing` | Desktop pairing information: the current token, port 39271 and conservative private LAN address candidates. Tauri-only; never exposed by the HTTP API |
| `list_serial_ports` | | `{name, description}[]` | |
| `machine_connect` | `port`, `baud`, `simulate` | | |
| `machine_discover` | | `DiscoveryReport` | Searches this computer's bounded private IPv4 networks for controllers that answer a GRBL status query. Refused while connected or while a scan runs (`docs/connection.md`) |
| `machine_discovery_cancel` | | | Stops scheduling new discovery probes; probes already in flight finish |
| `machine_disconnect` | | | Refused during a job |
| `machine_is_connected` | | `boolean` | |
| `machine_status` | | `GrblStatus` | Fails fast ("busy") during a job |
| `machine_jog` | `dx`, `dy`, `feed` | | **Screen** directions in mm; ≤ 1000 mm |
| `machine_home` / `machine_unlock` / `machine_set_origin` | | | `$H` / `$X` / `G10 L20 P1 X0 Y0` |
| `machine_frame` | `laserPercent` (optional) | | Traces the job extent. The laser is off unless `laserPercent` is given: then it is on at that power, 0.1 to 5 %. Refuses empty or out-of-bed |
| `machine_start` | | | Verifies safety, fingerprint, connection, single job |
| `machine_pause` / `machine_resume` / `machine_stop` | | | Real-time channel. Pause is refused when no job is running: use stop |
| `machine_send` | `line` | `string[]` | One typed command (the console box) and the reply lines. Only when a real machine is connected and no job is running; refuses laser-on, `$RST`, real-time characters and more than 80 characters (`docs/console.md`) |
| `machine_user_origin` | | `[x, y] \| null` | The stored User origin, in machine coordinates |
| `machine_clear_user_origin` | | | Forgets the stored User origin |
| `machine_set_user_origin` | | `[x, y]` | Stores the head's current machine position as the User origin and returns it. Refused while a job is running, and needs a connected machine (`docs/start-from.md`) | 
| `read_config_file` | `path` | `string` | Reads a machine or material JSON file and returns its text. Refuses a file over the size limit (`docs/config-formats.md`) | 
| `write_config_file` | `path`, `text` | | Writes a machine or material JSON file. Refuses text over the size limit |
| `boolean_paths` | `op`, `shapes` | `Path2D[]` | Shape tools: combines shapes (union, subtract, intersect or exclude). The first shape is the one worked on. The answer is empty when nothing is left. |
| `offset_paths` | `paths`, `deltaMm`, `rounded` | `Path2D[]` | Shape tools: offsets one shape outward (positive) or inward (negative); holes move the other way. |
| `import_materials` / `export_materials` | `path` (, `library`) | `MaterialLibrary` / – | JSON files |

## `GenerateResponse`

```ts
{
  gcode_preview: string;            // first 3000 lines
  line_count: number;
  segments: [x0, y0, x1, y1, kind][]; // kind 0 travel, 1 cut, 2 score, 3 fill, 4 engrave
  preview_simplified: boolean;      // true when decimated for display (> 150k moves)
  stats: { travel_mm, cut_mm, engrave_mm };
  safety: { errors: string[]; warnings: string[] };
  warnings: string[];               // objects that will not run, skipped images, ...
  estimated_seconds: number;
  estimated_travel_seconds?: number; // how much of that is the laser off (absent from older builds)
  estimate_modelled?: boolean;       // true when the estimate follows the machine's acceleration
}
```

## `PreparedJobManifest`

```ts
{
  id: string;                 // UUID of this prepared snapshot
  name: string;
  line_count: number;
  width_mm: number;
  height_mm: number;
  bounds: { min: { x: number; y: number }; max: { x: number; y: number } };
  start_from: 'absolute' | 'current_position' | 'user_origin';
  job_origin: string;         // top_left, center, ...
  created_at_unix_ms: number;
}
```

## `SendPairing`

```ts
{
  token: string;             // current Send to Laser token; never returned by the HTTP API
  port: number;              // 39271
  addresses: { ip: string; name: string }[];
}
```

The desktop pairing dialog uses this to build the QR URL. It offers a candidate list; the user
must choose when more than one plausible private LAN address remains.

## Send to Laser HTTP API

MakerLaser Desktop runs a LAN-only HTTP API on the fixed port **39271**. It exposes only the
current prepared job: it cannot run arbitrary G-code, read files or control the desktop. The
server accepts requests only from loopback and private/link-local addresses; public addresses
are refused with `403`.

The token is created when `prepare_job` succeeds and lives in the backend. It is never logged or
returned in an HTTP API response. The desktop-only `send_pairing` Tauri command gives it to the
pairing dialog, which puts it in the fragment of the phone URL and QR code. A new successful
preparation rotates the token and immediately invalidates the old one. Stopping, disconnecting or
reconnecting the machine does not rotate it.

Base URL: `http://<desktop-lan-address>:39271`. Every route requires one of:

```http
Authorization: Bearer <token>
X-MakerLaser-Token: <token>
```

Request bodies must be at most 16 KiB. JSON bodies must be `application/json` and contain only the
documented fields. All responses are JSON and carry `Cache-Control: no-store`.

The phone page is served by MakerLaser itself on this same local origin (same scheme, host and
port), so the API deliberately has no CORS support. Responses carry no
`Access-Control-Allow-Origin` header, `OPTIONS` is not an allowed method, and a page on another
origin cannot read the API's responses. Same-origin does not replace authentication: every route
still requires the token.

### Phone page

The Phase 3 phone remote is served by the same HTTP server, so it uses the same origin as the API:

| Method | Route | Authentication | Purpose |
|---|---|---|---|
| `GET` | `/` or `/index.html` | none | The embedded phone remote page |
| `GET` | `/remote.css` | none | The embedded stylesheet |
| `GET` | `/remote.js` | none | The embedded browser script |

These fixed assets are compiled into MakerLaser and work without internet access. They contain no
external scripts, styles, fonts or images. Only these exact `GET` paths are public; unknown paths
still return `404` and API methods still go through the token check.

The pairing dialog builds `http://<selected-private-lan-ip>:39271/#token=<token>`. The token is in
the URL fragment, which browsers do not send in the HTTP request line. The page reads it from
`location.hash`, keeps it in memory/session storage, sends it as `Authorization: Bearer <token>`,
and immediately clears it from the visible URL with `history.replaceState`. It never logs the
token or puts it in an API response, error message or HTML comment.

Static assets return `Cache-Control: no-store`, `X-Content-Type-Options: nosniff`,
`Referrer-Policy: no-referrer`, `X-Frame-Options: DENY`, `Cross-Origin-Resource-Policy: same-origin`
and a strict `Content-Security-Policy` that permits only same-origin scripts, styles and
connections and forbids framing. The page polls `GET /api/status` about once per second without
overlapping requests, pauses while hidden, and disables jog/frame/start when the machine is busy,
running, disconnected, locked in `Alarm` or the session has expired. Stop remains available while a
job is running. Unlock is available while the machine is idle, is highlighted in `Alarm`, and never
starts a job or switches the laser on. Frame is laser-off unless the user ticks **Frame with laser
on**; that option is never remembered, shows the paired power, and asks for confirmation before
firing. A `401` after a replacement `prepare_job` shows the new-QR-code message and stops control
attempts.


| Method | Route | Body | Purpose |
|---|---|---|---|
| `GET` | `/api/job` | none | The prepared job manifest and live capability flags |
| `GET` | `/api/status` | none | Connection, busy and machine status; never queues behind a running job |
| `POST` | `/api/jog` | `{ "dx": number, "dy": number, "feed": number }` | Jogs in screen directions with the prepared machine profile; absolute dx/dy at most 1000 mm, feed above zero and clamped to the machine maximum |
| `POST` | `/api/frame` | none, or `{ "laser": boolean }` | Traces the prepared job's extent. With `{"laser":true}` it fires the laser at the desktop-paired framing power (never a phone-chosen power) |
| `POST` | `/api/start` | none | Starts the prepared job |
| `POST` | `/api/stop` | none | Stops or aborts the current job; works even after the prepared job was cleared |
| `POST` | `/api/unlock` | none | Clears an `Alarm` lock (`$X`) through the desktop's controller; works even after the prepared job was cleared. It never starts, resumes or frames a job |

`GET /api/job` returns:

```ts
{
  job: PreparedJobManifest,   // no G-code, paths or token
  connected: boolean;
  busy: boolean;
  job_running: boolean;
  can_frame: boolean;
  can_jog: boolean;
  can_start: boolean;
  frame_laser_percent: number; // the desktop's framing power; the phone shows it but cannot set it
}
```

`POST /api/frame` with no body is the ordinary laser-off frame. A JSON body may contain only
`{"laser": true}` (or `false`): there is deliberately no power field. The S value comes from
`frame_laser_percent` in the Send session and is capped by the same Rust rule as the desktop
(5 % maximum). Any other field, including a power value, is a `400 bad_request`.

`GET /api/status` returns `{ connected, busy, job_running, machine }`; `machine` is the usual
`GrblStatus` or `null` while the controller is busy.

`POST /api/unlock` returns more than a plain success, because an accepted request is not proof
that the controller left `Alarm`:

```ts
{
  ok: true;
  outcome: 'unlocked' | 'not_ready' | 'sent';
  machine_state: 'idle' | 'hold' | 'alarm' | ... | null;
  message: string;
}
```

- `unlocked`: the controller reports `Idle` after `$X`.
- `not_ready`: `$X` was accepted, but the controller reports another non-Alarm state (`Hold`,
  `Door`, ...). Resolve it before starting.
- `sent`: `$X` was accepted, but the state could not be read back. The page says the command was
  sent and asks the user to check the machine; it does not claim readiness.

A controller that still reports `Alarm` returns `409 machine_locked`. A lost reply returns
`409 machine_timeout`: the command may have reached the machine, so check it before retrying.

Successful actions return `{ "ok": true }`. Errors have the shape:

```json
{ "error": { "code": "no_prepared_job", "message": "Prepare a job on the desktop first." } }
```

Codes:
- `400` `bad_request`, `invalid_jog`
- `401` `unauthorized`
- `403` `forbidden`
- `409` `no_prepared_job`, `not_frameable`, `not_startable`, `busy`, `machine_disconnected`,
  `machine_error`, `machine_locked`, `machine_timeout`
- `413` `payload_too_large`
- `500` `internal`

`404` and `405` are plain route/method errors. Start and Frame always use the prepared snapshot
and the current User origin; editing the project afterwards cannot change the job that runs.

## Events

`job-event` with a `type` tag: `progress {done,total}`, `message {text}`, `paused`, `resumed`,
`completed`, `aborted`, `failed {message}`.
