#!/usr/bin/env python3
"""Use this fork's committed release key when upstream CI secrets are absent."""

from __future__ import annotations

from pathlib import Path

def use_committed_keystore(app: Path) -> None:
    """Make the checked-in fork identity readable only by the build step."""
    repository_keystore = app / "release.jks"
    repository_properties = app / "keystore.properties"
    if not repository_keystore.is_file() or not repository_properties.is_file():
        raise FileNotFoundError("no committed fork signing identity")
    repository_keystore.chmod(0o600)
    repository_properties.chmod(0o600)
