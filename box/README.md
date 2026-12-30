# The server of a Fliks Box

A Fliks Box can run its own server. Its system starts it from one read-only file, a small Linux root cut out of the
production image: server, engine, web client, PostgreSQL 18, ffmpeg and the few tools they call.

| File | |
|---|---|
| `build.sh` | makes the file from a published image and two packages |
| `Dockerfile` | the tool image `build.sh` fetches those packages with, fixed by its digest |
| `root.py` | cuts the root out of an unpacked image and the unpacked packages `postgresql-18` and `liburing2` |
| `ffmpeg-libraries.txt` | licences of the libraries inside the ffmpeg package; `root.py` stops on one it does not name |
| `db` | first command the box runs, as its own user: `fliks-server db-start` with the settings of a small machine |
| `server` | second one, as another user: the engine, which runs `fliks-server` |

The file holds the licence text of each package in it, and `/usr/share/doc/SOURCES.txt`: each part, its exact
version and where its sources are. The packages are as recent as the image: its publish takes Ubuntu's updates, and
`build.sh` prints those the file is behind on.

The box gives each command its folder as `/data`, the films in `/media` and the database's password as the systemd
credential `db-password`. It reads four things back: the database's pid in `data/postmaster.pid`, the engine's sessions
on `127.0.0.1:4850` with the token of `conf/.engine-token`, the code of `conf/.setup-code` that the first account needs, and the dumps of `data/backups/pre-migration`. After an
update that does not work, it leaves the dump to put back as `/data/restore.dump`.

`server` puts that dump back before it starts, in two tries, then deletes it. While the database does not answer it
ends with an error and keeps the dump: the box starts it again. If both tries fail with the database up, the dump becomes
`/data/restore.failed.dump` and the server starts with the database as it is. Nothing tries that file again by itself:
renamed to `restore.dump`, it is tried at the next start. The next restore that works deletes it.

On a Raspberry Pi 4 or 5, `server` turns video conversion off when nobody has chosen a value yet: the first is too slow
for it, the second was not measured.
The streaming settings change it.

The other side is "The box's own server" in `os/README.md` of `fliks-app/fliks-os`.

```bash
box/build.sh ghcr.io/fliks-app/fliks:main server.squashfs
```
