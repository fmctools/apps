"""Build the digest-pinned CMF Arcade source with the SDK selected by FMC."""
import hashlib
from io import BytesIO
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from urllib.request import urlopen
from zipfile import ZipFile

SOURCE = "https://dugantada.github.io/CMF-Arcade/source/cmf-doom-r12.zip"
SHA256 = "9845ab5b73e1dedc26e2e3bf0b839132343132ac47e60e8d1a896075af4dc9d7"
SDK = Path(__file__).resolve().parents[2] / ".sdk/wp2-apps"


def compile_port(out):
    local = os.environ.get("CMF_DOOM_SOURCE")
    if local:
        data = Path(local).read_bytes()
    else:
        with urlopen(SOURCE, timeout=60) as response:
            data = response.read(2_000_000)
    if hashlib.sha256(data).hexdigest() != SHA256:
        raise ValueError("CMF Doom source archive checksum mismatch")
    with TemporaryDirectory(prefix="cmf-source-") as temp:
        with ZipFile(BytesIO(data)) as archive:
            archive.extractall(temp)
        builder = Path(temp) / "cmf-doom/build_app.py"
        # The port needs the 96px PNG that FMC renders beside the .wp2icon file.
        if icon := os.environ.get("WP2_ICON"):
            (builder.parent / "icon.png").write_bytes(Path(icon).with_suffix(".png").read_bytes())
        subprocess.run([sys.executable, "-B", builder, "--sdk", SDK,
                        "--assembly", out / "doom.s"], check=True)


if __name__ == "__main__":
    compile_port(Path(sys.argv[1]))
