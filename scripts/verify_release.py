#!/usr/bin/env python3
"""Check downloaded Windows/Linux updater assets against the embedded Tauri key.

Usage: python3 scripts/verify_release.py <directory> <version>
Requires the Python cryptography package.
"""
import base64
import hashlib
import json
import sys
from pathlib import Path
from urllib.parse import unquote, urlparse

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey


def require(condition, message):
    if not condition:
        raise ValueError(message)


def verify(directory, version):
    root = Path(__file__).resolve().parents[1]
    config = json.loads((root / "src-tauri/tauri.conf.json").read_text())
    pubkey = base64.b64decode(config["plugins"]["updater"]["pubkey"])
    packet = base64.b64decode(pubkey.splitlines()[1], validate=True)
    require(packet[:2] == b"Ed", "unexpected public key format")
    key = Ed25519PublicKey.from_public_bytes(packet[10:])
    manifest = json.loads((directory / "latest.json").read_text())
    require(manifest["version"].removeprefix("v") == version, "wrong feed version")
    platforms = manifest["platforms"]
    required = {"linux-x86_64": ".AppImage", "linux-x86_64-appimage": ".AppImage",
                "linux-x86_64-deb": ".deb", "windows-x86_64": ".exe",
                "windows-x86_64-nsis": ".exe"}
    verified = set()
    for platform, extension in required.items():
        entry = platforms[platform]
        url = urlparse(entry["url"])
        prefix = f"/AlexandreSag/kotoba-live/releases/download/v{version}/"
        require(url.scheme == "https" and url.netloc == "github.com" and
                url.path.startswith(prefix), f"unexpected asset URL for {platform}")
        filename = unquote(url.path.split("/")[-1])
        require(filename.endswith(extension) and Path(filename).name == filename,
                f"unexpected asset name for {platform}")
        asset = directory / filename
        signature = (directory / (filename + ".sig")).read_text().strip()
        require(signature == entry["signature"].strip(), f"feed signature mismatch for {platform}")
        if filename in verified:
            continue
        _, encoded, comment, global_sig = base64.b64decode(signature).splitlines()
        sig = base64.b64decode(encoded, validate=True)
        require(sig[:2] == b"ED" and sig[2:10] == packet[2:10], "unexpected signing key")
        require(comment.startswith(b"trusted comment: "), "missing trusted comment")
        trusted = comment[len(b"trusted comment: "):]
        key.verify(base64.b64decode(global_sig, validate=True), sig[10:] + trusted)
        require(f"version:{version}".encode() in trusted.split(b"\t"), "wrong signed version")
        with asset.open("rb") as stream:
            digest = hashlib.file_digest(stream, "blake2b").digest()
        key.verify(sig[10:], digest)
        verified.add(filename)
        print(f"Verified {filename}")


if __name__ == "__main__":
    verify(Path(sys.argv[1]), sys.argv[2])
