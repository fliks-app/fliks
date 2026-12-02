# Optimization workers

The server's own engine optimizes the library. More machines can help: each one runs the Fliks engine as a worker with a token made in Settings > Optimization workers.

Start a worker with two variables (the Workers screen shows the command when it issues a token):

```
FLIKS_WORKER_URL=https://fliks.example.com FLIKS_WORKER_TOKEN=fkw_... fliks-engine
```

- Use an `https://` URL outside your LAN. The token and the encoded files travel in it.
- Set the server's public URL in General settings: a worker without library access reads files from it.
- Behind nginx, set `client_max_body_size 16m;` or more: files are uploaded in 8 MiB pieces.
- `FLIKS_TRANSCODE_DIR` is the worker's work folder; keep room for one output per running job.

## Docker

Run the engine image with the two variables and a volume on `FLIKS_TRANSCODE_DIR`.

## Windows

Run the released `fliks-engine.exe` as a service, for example with NSSM:

```
nssm install FliksWorker C:\fliks\fliks-engine.exe
nssm set FliksWorker AppEnvironmentExtra FLIKS_WORKER_URL=https://fliks.example.com FLIKS_WORKER_TOKEN=fkw_... FLIKS_TRANSCODE_DIR=D:\fliks-work
nssm start FliksWorker
```

NSSM runs the service as LocalSystem, which cannot sign in to an SMB share that needs a user name and password. With shared folders, run the service as a user that can open the share: `nssm set FliksWorker ObjectName .\<user> <password>`.

## macOS

Apple Silicon only (the engine ships for darwin-arm64).

Create `~/Library/LaunchAgents/app.fliks.worker.plist` with the binary as `ProgramArguments`, the three variables under `EnvironmentVariables`, and `RunAtLoad` and `KeepAlive` set to true, then:

```
launchctl bootstrap gui/$UID ~/Library/LaunchAgents/app.fliks.worker.plist
```

## Shared folders

A worker that mounts the library (access "Shared folders") needs path mappings when its paths differ from the server's, for example `/media/films` on the server and `Z:\films` on a Windows worker.

## Which machine encodes

An encode that a GPU can do goes to a GPU, on the server or on a worker; a CPU takes it only when no online GPU encodes that codec. In Settings > Optimization, each device of each worker has its own job limit; set 0 to keep a device out of encodes (it still runs verifications and metadata edits).

A worker that cannot open a file of a shared folder hands the job back to the queue for another machine, and gets no more jobs until it restarts or its token's access changes.

## Playback nodes

A worker can also run on-demand playback for the main engine (the "front"): the front sends a transcode or a remux of a session to the node, and every segment comes back through the front, so clients, account limits and the admin pages do not change. Make a token in Settings > Optimization workers, then set its role (`playback`: playback only, `both`: playback and optimization jobs), its URL (the address the front dials), optional caps (sessions, transcodes) and the node settings (ffmpeg slots, render node and so on). The policy that decides which sessions go to nodes is in Settings > Streaming: `local` (default), `spill`, `prefer` or `only`.

Start the node with the three worker variables and the address its listener binds:

```
FLIKS_WORKER_URL=https://fliks.example.com FLIKS_WORKER_TOKEN=fkw_... FLIKS_NODE_LISTEN=0.0.0.0:4850 fliks-engine
```

- The front dials the token's URL on that port: it must be reachable from the main engine. Plain `http://` is accepted only for a private address (loopback, private, link-local, ULA) or a single-label, `.local`, `.lan` or `.home.arpa` host. Off the LAN, put a TLS proxy in front of the listener and use an `https://` URL. The private-host rule only reads the address, it never resolves the name: use an IP literal or a name you control. The URL carries no credentials, query or fragment.
- The listener answers only the front, with a token the server derives from its secret. It never takes a user credential.
- The front and every node run the exact same engine version; a node that differs is not used. It follows the front by itself (see below). The state of each node, its devices and its load are on the Workers page.
- With `pathAccess: shared` the node reads the media at the mapped paths; with `none` it reads over HTTP from the server's public URL (set it in General settings: it must be `https://` off the LAN).

### Self-update

A node updates its own executable to the version of the front, when this server pins that release (the front must run the release listed in the server's `engine.lock`; otherwise the node shows `front_version_unpinned`). It downloads the release from GitHub, checks the file against the digest the server sends and against the release's own `.sha256`, runs it with `--version`, swaps it in and exits with code 75. On Windows and macOS the `tools/` and `karaoke/` folders next to the executable are updated with it. A Linux binary updates the executable only: its ffmpeg stays yours, and Docker is the recommended way to run a Linux node.

- Run the node under a service manager that restarts the process after any exit: NSSM (the default restarts), launchd `KeepAlive`, systemd `Restart=always`. Exit code 75 means "restart me".
- The service account needs write access to the folder holding the executable (`not_writable` otherwise). `FLIKS_NODE_SELF_UPDATE=false` turns the update off (`opted_out`).
- A new binary that crashes at start three times in two minutes is rolled back and that version is not tried again (`failed`: update the node by hand). One that hangs without crashing is not rolled back: restore the `.old` files next to the executable.
- Residuals: whoever can answer the node's hello (the server, or someone on the LAN while the worker URL is `http://`) can name another genuine release, an older one included; nobody can make a node run a binary GitHub does not publish. Use an `https://` worker URL.

### Docker

Run the fliks image, at the same tag as the front, with the command `fliks-engine` and the node variables. That image is built from the engine image its front runs, so the versions match by construction and the node follows the same image updates. Disable the image's health check (`healthcheck: {disable: true}` in compose, or `--no-healthcheck`): it calls the server, which does not run there.

```
services:
  fliks-node:
    image: ghcr.io/fliks-app/fliks:<the front's tag>
    command: fliks-engine
    healthcheck: {disable: true}
    environment:
      FLIKS_WORKER_URL: https://fliks.example.com
      FLIKS_WORKER_TOKEN: fkw_...
      FLIKS_NODE_LISTEN: 0.0.0.0:4850
    ports: ["4850:4850"]
```
