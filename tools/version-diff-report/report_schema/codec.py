"""report_schema の dataclass と dict・JSON 文字列の相互変換。

- 知らない schema_version は SchemaVersionError で拒否する
- 知らないフィールドは無視する（フィールドの追加は版を上げずに行うため）
"""

from __future__ import annotations

import dataclasses
import json
import types
import typing
from typing import Any, TypeVar

from .model import SCHEMA_VERSION, TEXT_LIMIT_BYTES

T = TypeVar("T")


class SchemaVersionError(Exception):
    """JSON の schema_version が、この実装の知っている版と違う"""


class SchemaDecodeError(Exception):
    """JSON の形が dataclass の定義と合わない"""


def to_dict(obj: Any) -> Any:
    """dataclass を JSON に書ける値に変換する（tuple → list、dict のキー → 文字列）"""
    if dataclasses.is_dataclass(obj) and not isinstance(obj, type):
        result: dict[str, Any] = {}
        names = [f.name for f in dataclasses.fields(obj)]
        # schema_version はファイルの先頭に置く
        if "schema_version" in names:
            names.remove("schema_version")
            names.insert(0, "schema_version")
        for name in names:
            result[name] = to_dict(getattr(obj, name))
        return result
    if isinstance(obj, (list, tuple)):
        return [to_dict(v) for v in obj]
    if isinstance(obj, dict):
        return {str(k): to_dict(v) for k, v in obj.items()}
    return obj


def dumps(obj: Any) -> str:
    """dataclass → JSON 文字列（UTF-8 のまま、インデント 1、キーは定義順）"""
    return json.dumps(to_dict(obj), ensure_ascii=False, indent=1) + "\n"


def from_dict(cls: type[T], data: Any) -> T:
    """dict → dataclass。schema_version を持つ型では版を検査する"""
    if isinstance(data, dict) and "schema_version" in {f.name for f in dataclasses.fields(cls)}:
        version = data.get("schema_version")
        if version != SCHEMA_VERSION:
            raise SchemaVersionError(
                f"unsupported schema_version {version!r} (expected {SCHEMA_VERSION})"
            )
    return _decode(cls, data, cls.__name__)


def loads(cls: type[T], text: str) -> T:
    """JSON 文字列 → dataclass"""
    return from_dict(cls, json.loads(text))


def _decode(tp: Any, value: Any, where: str) -> Any:
    origin = typing.get_origin(tp)
    args = typing.get_args(tp)

    if origin in (typing.Union, types.UnionType):
        if value is None and type(None) in args:
            return None
        non_none = [a for a in args if a is not type(None)]
        return _decode(non_none[0], value, where)

    if dataclasses.is_dataclass(tp):
        if not isinstance(value, dict):
            raise SchemaDecodeError(f"{where}: expected an object")
        hints = typing.get_type_hints(tp)
        kwargs = {}
        for f in dataclasses.fields(tp):
            if f.name in value:
                kwargs[f.name] = _decode(hints[f.name], value[f.name], f"{where}.{f.name}")
            elif f.default is dataclasses.MISSING and f.default_factory is dataclasses.MISSING:
                raise SchemaDecodeError(f"{where}: missing field '{f.name}'")
        return tp(**kwargs)

    if origin is tuple:
        if not isinstance(value, list):
            raise SchemaDecodeError(f"{where}: expected an array")
        return tuple(_decode(args[0], v, f"{where}[]") for v in value)

    if origin is dict:
        if not isinstance(value, dict):
            raise SchemaDecodeError(f"{where}: expected an object")
        key_type, value_type = args
        return {
            _decode_key(key_type, k): _decode(value_type, v, f"{where}.{k}")
            for k, v in value.items()
        }

    # str / int / bool / 素の dict（check.json）などはそのまま
    return value


def _decode_key(key_type: Any, key: str) -> Any:
    if key_type is not int:
        return key
    try:
        return int(key)
    except ValueError as e:
        raise SchemaDecodeError(f"expected an integer key, got {key!r}") from e


def truncate_text(text: str, limit_bytes: int = TEXT_LIMIT_BYTES) -> tuple[str, bool]:
    """UTF-8 で limit_bytes を超えるテキストを切り詰める。(結果, 切り詰めたか)"""
    encoded = text.encode("utf-8")
    if len(encoded) <= limit_bytes:
        return text, False
    return encoded[:limit_bytes].decode("utf-8", "ignore"), True
