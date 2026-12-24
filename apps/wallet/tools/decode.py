"""Reads the screens `cargo test screens_for_a_decoder` wrote with zxing-cpp and checks every payload.

    WALLET_SCREENS=/tmp/w cargo test -p wallet screens_for_a_decoder --target <host>
    uv run --with zxing-cpp --with pillow python apps/wallet/tools/decode.py /tmp/w
"""
import sys
from pathlib import Path

import zxingcpp
from PIL import Image

FORMATS = {"Qr": zxingcpp.BarcodeFormat.QRCode, "Code128": zxingcpp.BarcodeFormat.Code128,
           "Pdf417": zxingcpp.BarcodeFormat.PDF417}

root = Path(sys.argv[1])
bad = 0
lines = (root / "manifest.tsv").read_text().splitlines()
for line in lines:
    name, kind, module, hexdata = line.split("\t")
    want = bytes.fromhex(hexdata)
    found = zxingcpp.read_barcodes(Image.open(root / name), formats=FORMATS[kind])
    got = found[0].bytes if found else None
    ok = got == want
    bad += not ok
    print(f"{'ok  ' if ok else 'FAIL'} {name:28} {module} px/module  {len(want)} bytes", "" if ok else repr(got))
print(f"{len(lines) - bad} of {len(lines)} decoded")
sys.exit(1 if bad else 0)
