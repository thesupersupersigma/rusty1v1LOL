#!/usr/bin/env bash
# Makes data/original/ and ignored/assets/ from your own copy of the game: tools/gen-data.sh --help
exec python3 "$(dirname "$0")/gen_data.py" "$@"
