"""Stamp a Luzzu release so Luzzu will accept it as an update.

Usage:  python sign_update.py <release.zip> <version> <download-url>
Writes latest.json next to the zip. Upload both; latest.json goes at Luzzu's UPDATE_URL.

The secret key stays at C:\\Users\\<you>\\LuzzuSigning\\luzzu-update-key.pem.
Never share it, never put it in the code. Keep a backup copy somewhere safe (USB stick):
if it is lost, a new key means a new Luzzu that everyone must install by hand.
"""
import json
import pathlib
import sys

from cryptography.hazmat.primitives import serialization

KEY = pathlib.Path.home() / "LuzzuSigning" / "luzzu-update-key.pem"


def main() -> None:
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    zip_path, version, url = pathlib.Path(sys.argv[1]), sys.argv[2], sys.argv[3]
    if not url.startswith("https://"):
        sys.exit("The download address must start with https://")
    key = serialization.load_pem_private_key(KEY.read_bytes(), password=None)
    sig = key.sign(zip_path.read_bytes()).hex()
    out = zip_path.with_name("latest.json")
    out.write_text(json.dumps({"version": version, "url": url, "sig": sig}, indent=2))
    print(f"Stamped {zip_path.name} as Luzzu {version}: {out}")


if __name__ == "__main__":
    main()
