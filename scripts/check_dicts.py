#!/usr/bin/env python3
"""Static validation gate for herdr-cn Host Dictionary and Agent Dictionary TOML files."""

from __future__ import annotations

import datetime
import re
import sys
import tomllib
import unicodedata
from pathlib import Path
from typing import Any
from urllib.parse import urlparse

VALID_KINDS = {"host", "agent"}
TARGET_RE = re.compile(r"^[a-z0-9][a-z0-9_-]*$")
ISO_DATE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}$")
SLASH_CMD_RE = re.compile(r"^/[A-Za-z0-9][A-Za-z0-9_-]*$")
CJK_RE = re.compile(r"[\u4e00-\u9fff]")

ZH_MIN_COLS = 8
ZH_MAX_COLS = 20
DETAIL_MIN_COLS = 24
DETAIL_MAX_COLS = 56
USAGE_MAX_COLS = 25


def display_width(text: str) -> int:
    return sum(2 if unicodedata.east_asian_width(ch) in ("W", "F") else 1 for ch in text)


def _has_newline(text: str) -> bool:
    return "\n" in text or "\r" in text


def _is_http_url(value: Any) -> bool:
    if not isinstance(value, str) or not value.strip():
        return False
    parsed = urlparse(value)
    return parsed.scheme in {"http", "https"} and bool(parsed.netloc)


def _validate_meta(path: Path, data: dict[str, Any]) -> list[str]:
    errors: list[str] = []
    meta = data.get("meta")
    if not isinstance(meta, dict):
        return [f"{path}: [meta] section is required"]

    kind = meta.get("kind")
    if kind not in VALID_KINDS:
        errors.append(f"{path}: [meta].kind must be one of {sorted(VALID_KINDS)}, got {kind!r}")

    target = meta.get("target")
    if not isinstance(target, str) or not TARGET_RE.match(target):
        errors.append(f"{path}: [meta].target must be a lowercase identifier, got {target!r}")
    elif kind == "host" and target != "herdr":
        errors.append(f"{path}: [meta].target must be 'herdr' when kind='host', got {target!r}")

    if kind == "host":
        upstream_version = meta.get("upstream_version")
        if not isinstance(upstream_version, str) or not upstream_version.strip():
            errors.append(f"{path}: [meta].upstream_version is required for host dictionary")

    en_doc_url = meta.get("en_doc_url")
    if not _is_http_url(en_doc_url):
        errors.append(f"{path}: [meta].en_doc_url must be a valid http(s) URL, got {en_doc_url!r}")

    zh_doc_url = meta.get("zh_doc_url")
    if zh_doc_url != "none" and not _is_http_url(zh_doc_url):
        errors.append(
            f"{path}: [meta].zh_doc_url must be a valid http(s) URL or 'none', got {zh_doc_url!r}"
        )

    verified_at = meta.get("verified_at")
    if not isinstance(verified_at, str) or not ISO_DATE_RE.match(verified_at):
        errors.append(f"{path}: [meta].verified_at must be YYYY-MM-DD, got {verified_at!r}")
    else:
        try:
            datetime.date.fromisoformat(verified_at)
        except ValueError:
            errors.append(f"{path}: [meta].verified_at is not a valid calendar date: {verified_at!r}")

    return errors


def _validate_entries(path: Path, data: dict[str, Any]) -> list[str]:
    errors: list[str] = []
    entries = data.get("entries")
    if not isinstance(entries, list) or len(entries) == 0:
        return [f"{path}: [[entries]] must be a non-empty array of tables"]

    meta = data.get("meta")
    kind = meta.get("kind") if isinstance(meta, dict) else None

    seen_keys: dict[str, int] = {}
    for idx, entry in enumerate(entries, start=1):
        if not isinstance(entry, dict):
            errors.append(f"{path}: entries[{idx}] must be a table")
            continue

        en = entry.get("en")
        if not isinstance(en, str) or not en.strip():
            errors.append(f"{path}: entries[{idx}].en is required and must be non-empty")
            label = f"entries[{idx}]"
        else:
            label = f"entries[{idx}] ({en!r})"
            if _has_newline(en):
                errors.append(f"{path}: {label}.en must be single-line")
            if en != en.strip():
                errors.append(f"{path}: {label}.en must not have leading or trailing whitespace")
            if kind == "agent" and not SLASH_CMD_RE.match(en):
                errors.append(
                    f"{path}: {label}.en must be a valid Built-in Slash Command (e.g. '/compact'), got {en!r}"
                )
            if en in seen_keys:
                errors.append(
                    f"{path}: {label}: duplicate trigger key 'en' (first seen at entries[{seen_keys[en]}])"
                )
            else:
                seen_keys[en] = idx

        zh = entry.get("zh")
        if not isinstance(zh, str) or not zh.strip():
            errors.append(f"{path}: {label}.zh is required and must be non-empty")
        else:
            if _has_newline(zh):
                errors.append(f"{path}: {label}.zh must be single-line")
            if not CJK_RE.search(zh):
                errors.append(f"{path}: {label}.zh must contain Chinese characters, got {zh!r}")
            if zh.endswith("。"):
                errors.append(f"{path}: {label}.zh must not end with '。', got {zh!r}")
            zh_cols = display_width(zh)
            if not (ZH_MIN_COLS <= zh_cols <= ZH_MAX_COLS):
                errors.append(
                    f"{path}: {label}.zh width is {zh_cols} cols (expected {ZH_MIN_COLS}..{ZH_MAX_COLS} cols / 4..10 汉字宽): {zh!r}"
                )

        detail = entry.get("detail", "")
        if not isinstance(detail, str):
            errors.append(f"{path}: {label}.detail must be a string")
        elif detail:
            if _has_newline(detail):
                errors.append(f"{path}: {label}.detail must be single-line")
            detail_cols = display_width(detail)
            if not (DETAIL_MIN_COLS <= detail_cols <= DETAIL_MAX_COLS):
                errors.append(
                    f"{path}: {label}.detail width is {detail_cols} cols (expected {DETAIL_MIN_COLS}..{DETAIL_MAX_COLS} cols / 12..28 汉字宽): {detail!r}"
                )

        usage = entry.get("usage", "")
        if not isinstance(usage, str):
            errors.append(f"{path}: {label}.usage must be a string")
        elif usage:
            if _has_newline(usage):
                errors.append(f"{path}: {label}.usage must be single-line")
            usage_cols = display_width(usage)
            if usage_cols > USAGE_MAX_COLS:
                errors.append(
                    f"{path}: {label}.usage width is {usage_cols} cols (expected <= {USAGE_MAX_COLS} cols): {usage!r}"
                )

        en_desc_prefix = entry.get("en_desc_prefix", "")
        if not isinstance(en_desc_prefix, str):
            errors.append(f"{path}: {label}.en_desc_prefix must be a string")
        elif en_desc_prefix and _has_newline(en_desc_prefix):
            errors.append(f"{path}: {label}.en_desc_prefix must be single-line")

    return errors


def validate_dictionary_file(path: Path) -> list[str]:
    try:
        with path.open("rb") as fh:
            data = tomllib.load(fh)
    except OSError as exc:
        return [f"{path}: unable to read file: {exc}"]
    except tomllib.TOMLDecodeError as exc:
        return [f"{path}: invalid TOML syntax: {exc}"]

    errors = _validate_meta(path, data)
    errors.extend(_validate_entries(path, data))
    return errors


def resolve_targets(raw_targets: list[Path]) -> tuple[list[Path], list[str]]:
    files: list[Path] = []
    errors: list[str] = []
    for target in raw_targets:
        if not target.exists():
            errors.append(f"{target}: path does not exist")
        elif target.is_dir():
            found = sorted(target.glob("*.toml"))
            if not found:
                errors.append(f"{target}: no .toml dictionary files found in directory")
            else:
                files.extend(found)
        else:
            files.append(target)
    return files, errors


def main(argv: list[str] | None = None) -> int:
    args = sys.argv[1:] if argv is None else argv
    raw_targets = [Path(arg) for arg in args] if args else [Path("dicts")]
    files, all_errors = resolve_targets(raw_targets)
    for file_path in files:
        all_errors.extend(validate_dictionary_file(file_path))

    if all_errors:
        for err in all_errors:
            print(err, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
