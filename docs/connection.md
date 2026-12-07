# Machine connection setting

A machine profile can say how MakerLaser reaches the machine:

| Kind | Meaning | Address | Port |
|---|---|---|---|
| `serial` | USB serial port (the default, and how it has always worked) | not used | not used |
| `websocket` | WebSocket to a network controller such as FluidNC | host name or IPv4 address | `0` = usual port, 81 |
| `telnet` | Raw TCP (Telnet) to a network controller such as FluidNC | host name or IPv4 address | `0` = usual port, 23 |

All three connect. Over the network, MakerLaser speaks the same GRBL protocol as over USB: jogging,
Set origin, Frame, the console box, jobs, Pause, Resume and STOP all work the same way.

## Where to set it

Machine window, **Connection**: choose WebSocket (FluidNC) or Telnet, type the address and, if needed,
the port. Choosing a preset or importing a machine file that has no connection sets the machine back
to USB serial.

## Finding a laser on the network

**Find lasers on network** (Machine window, and the console while a network kind is selected) searches
only this computer's private IPv4 networks. It is read-only and never changes the saved connection until
you press **Use this laser** on a result.

- Only RFC1918 private addresses on real adapters are searched. VPN, container and virtual adapters are
  ignored. APIPA (`169.254.x.x`) is used only when there is no normal private address.
- Only the two services MakerLaser already uses are opened: port **80** (FluidNC WebUI/WebSocket) and
  port **23** (Telnet). It is not a general port scan.
- A network is capped at 256 addresses. A wider prefix (for example a `/16` home network) is reduced to
  the `/24` that contains this computer; a narrower prefix (`/25`–`/30`) is honoured.
- An open port is not enough. The endpoint must answer GRBL's harmless status query `?` with a valid
  status report. That is the only thing discovery sends; it never sends homing, unlock, jog or G-code,
  and it closes the probe connection before moving on.
- Probes run about 24 at a time with a 250 ms connect timeout and under a second to identify. A normal
  `/24` finishes in roughly 10 seconds.
- **Cancel** stops scheduling new probes; the few already running finish within a second. A failed or
  empty search leaves the existing address untouched, and manual entry always stays available.
- Searching is refused while connected or reconnecting, and connecting is refused while a search is
  running, so a probe cannot compete with an active FluidNC client.
- Selecting a result writes the normal `{ kind, host, port }` connection. WebSocket on port 80 is used
  when a host answered on both transports; a confirmed Telnet alternative is shown but not selected.

## Connecting

In the console, untick **Simulator** and press **Connect**. For a network machine the console shows
the address instead of the serial port and baud rate. The laser and the computer must be on the same
network.

- Use the IP address if the name (for example `fluidnc.local`) is not found. Names ending in `.local`
  need the computer to support mDNS; Windows 10 and later normally do.
- FluidNC normally accepts several network clients, so its own web page (WebUI) can stay open, but
  the limit varies by version and configuration and only one program should send a job at a time.
  MakerLaser does not rely on a second connection being safe: discovery is refused while connected,
  and connecting is refused while a search is running.
- A FluidNC board does not reset when MakerLaser connects (a USB board usually does), so a position or
  origin set earlier is kept.

## When the network drops

If nothing arrives for 3 seconds, MakerLaser asks the controller for a status report. If that is not
answered within 8 more seconds, the connection is treated as lost: a running job stops with an error,
and you connect again. The controller finishes only what is already in its small buffer (a few lines)
and then waits. **Use the laser's own power switch or emergency stop if the head keeps moving.**

## In files

A machine file ({"format": "makerlaser.machine", "version": 1, ...}) gets an optional `connection` as its last field:

```json
"connection": { "kind": "websocket", "host": "fluidnc.local", "port": 0 }
```

- Left out entirely for USB serial, so existing files are unchanged and old files open as USB serial.
- `host`: letters, digits, hyphens and dots only. No `http://`, no spaces, no path and no `:port`: the port is separate.
  An all-number address must be a valid IPv4 address (four numbers from 0 to 255).
- `port`: a whole number from 0 to 65535; `0` means the usual port for the kind.
- A bad `connection` makes the whole machine file fail to import, with a message that names the field.
- Fields it does not know inside `connection` are ignored.

In the project (`.mlp`) the same object is `machine.connection`, and is also left out for USB serial.

## FluidNC ports

FluidNC accepts raw TCP on port 23 by default and WebSocket on port 81, which is the HTTP port plus one. FluidNC v4.0.0 and
v4.0.1 used port 80 for WebSockets, so type the port if you have one of those:
http://wiki.fluidnc.com/en/support/interface/websockets

## Rust

`ConnectionKind`, `ConnectionSettings` and `host_problem` are in `packages/common/src/machine.rs`, with
`MachineProfile::uses_network()`. `host_problem` and `hostProblem` (`apps/desktop-ui/src/lib/connectionSettings.ts`)
must stay in step.

The network link is `packages/machine/src/net.rs`, written with the standard library only (no extra crates): a
small WebSocket client (handshake, masked text frames out, text, binary, ping and close frames in; FluidNC's web
interface messages such as `CURRENT_ID:` are dropped line by line without discarding bundled GRBL replies) and a plain TCP link for Telnet. `GrblController::connect_network`
uses it, and everything above the link (character-counting streaming, STOP through the real-time handle) is the
same code as for USB. `machine_connect` in `apps/rust-core` picks the link from the machine's connection setting;
the simulator ignores it.
