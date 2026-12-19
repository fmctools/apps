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

SOURCE = "https://dugantada.github.io/CMF-Arcade/source/cmf-doom-r5.zip"
SHA256 = "1ec4c6f8f70e3bb6c53019d9dde4c53cda73ceac54e83fcad5c0eff1a05ac472"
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
        subprocess.run([sys.executable, "-B", builder, "--sdk", SDK,
                        "--assembly", out / "doom.s"], check=True)


if __name__ == "__main__":
    compile_port(Path(sys.argv[1]))
