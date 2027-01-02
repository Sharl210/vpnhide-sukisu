#!/usr/bin/env python3
"""Use this fork's committed release key when upstream CI secrets are absent."""

from __future__ import annotations

import os
from pathlib import Path


def use_committed_keystore(app: Path) -> None:
    """Make the checked-in fork identity readable only by the build step."""
    repository_keystore = app / "release.jks"
    repository_properties = app / "keystore.properties"
    if not repository_keystore.is_file() or not repository_properties.is_file():
        raise FileNotFoundError("no committed fork signing identity")
    repository_keystore.chmod(0o600)
    repository_properties.chmod(0o600)
    values = {}
    for line in repository_properties.read_text(encoding="utf-8").splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        key, separator, value = line.partition("=")
        if separator:
            values[key.strip()] = value.strip()
    if not values.get("keyAlias") or not values.get("password"):
        raise ValueError("committed signing identity is incomplete")
    os.environ["KEY_ALIAS"] = values["keyAlias"]
    os.environ["KEYSTORE_PASSWORD"] = values["password"]
