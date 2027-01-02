#!/usr/bin/env python3
"""Save Wrist Deck's desktop login password for the UNLOCK pad (hidden input, mode 0600)."""
from __future__ import annotations

import getpass
import os
from pathlib import Path
import sys
import tempfile

TARGET = Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "wrist-deck" / "unlock-password"


def main() -> int:
    if not sys.stdin.isatty():
        print("Run this in a terminal: it asks for the password without showing it.", file=sys.stderr)
        return 1
    try:
        password = getpass.getpass("Desktop login password: ")
        again = getpass.getpass("Again: ")
    except (EOFError, KeyboardInterrupt):
        print("\nCancelled; nothing changed.", file=sys.stderr)
        return 1
    if password != again:
        print("The two entries differed; nothing changed.", file=sys.stderr)
        return 1
    if not password:
        print("Empty password; nothing changed.", file=sys.stderr)
        return 1
    if any(ord(ch) < 32 or ord(ch) == 127 for ch in password):
        print("Password has a control character; nothing changed.", file=sys.stderr)
        return 1
    TARGET.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp = tempfile.mkstemp(prefix=".unlock-password.", dir=TARGET.parent)
    try:
        os.fchmod(fd, 0o600)
        with os.fdopen(fd, "w", encoding="utf-8") as handle:
            handle.write(password + "\n")
        os.replace(tmp, TARGET)
    finally:
        try:
            os.unlink(tmp)
        except FileNotFoundError:
            pass
    print(f"Saved in {TARGET} (mode 600).")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
