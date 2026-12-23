#!/usr/bin/env bash
# Two of the fonts may live inside the app but not lie about as files, so here they are only locked.
# seal.sh lock|open <from> <to>, with the owner's key in MAWJ_SIGNING.
set -euo pipefail
MAWJ_SEAL="$(printf '%s' "${MAWJ_SIGNING:?}" | tr -d '[:space:]' | sha256sum | cut -d' ' -f1)"; export MAWJ_SEAL
how=-e; [ "$1" = open ] && how=-d
openssl enc -aes-256-cbc $how -pbkdf2 -iter 300000 -md sha256 -pass env:MAWJ_SEAL -in "$2" -out "$3"
