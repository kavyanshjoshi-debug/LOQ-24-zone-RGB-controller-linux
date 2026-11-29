#!/bin/sh
set -e
if [ "$1" = "0" ] || [ "$1" = "remove" ]; then
  if command -v systemctl >/dev/null 2>&1; then
    systemctl disable --now loq-keyd.service || true
  fi
fi
