#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
usage: tools/serve-web.sh [--port <n>] [--bind <addr>] [--help]

Serves dist/web/ (build it first with tools/build-web.sh) on 0.0.0.0 (or --bind), port 8787 by
default, so that machines on the LAN or tailnet can play. Stop with Ctrl-C.
dist/web/ contains the original game's assets: never forward this port to the internet.
USAGE
}
port=8787
bind=0.0.0.0
while [ $# -gt 0 ]; do
  case "$1" in
    -h | --help) usage; exit 0 ;;
    --port) [ $# -ge 2 ] || { usage >&2; exit 2; }; port=$2; shift 2 ;;
    --bind) [ $# -ge 2 ] || { usage >&2; exit 2; }; bind=$2; shift 2 ;;
    *) usage >&2; exit 2 ;;
  esac
done
[[ $port =~ ^[0-9]+$ ]] || { usage >&2; exit 2; }

root=$(cd "$(dirname "$0")/.." && pwd)/dist/web
[ -f "$root/index.html" ] || { echo "error: $root/index.html is missing; run tools/build-web.sh first" >&2; exit 1; }
for ip in $(tailscale ip -4 2>/dev/null || true); do echo "tailnet: http://$ip:$port"; done
echo "serving $root on $bind:$port"
exec python3 -I -c '
import functools, http.server, sys

class Handler(http.server.SimpleHTTPRequestHandler):
    extensions_map = {**http.server.SimpleHTTPRequestHandler.extensions_map,
                      ".wasm": "application/wasm", ".js": "text/javascript", ".html": "text/html; charset=utf-8",
                      ".glb": "model/gltf-binary", ".ogg": "audio/ogg", ".png": "image/png",
                      ".ron": "text/plain; charset=utf-8"}

    def end_headers(self):
        self.send_header("Cache-Control", "no-cache")  # a rebuild must be picked up
        super().end_headers()

handler = functools.partial(Handler, directory=sys.argv[1])
http.server.ThreadingHTTPServer((sys.argv[3], int(sys.argv[2])), handler).serve_forever()
' "$root" "$port" "$bind"
