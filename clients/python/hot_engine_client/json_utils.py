"""严格 JSON 解析与序列化（Python 消费端，用于清单与调试传输）。

标准库 :mod:`json` 默认接受重复键与过深嵌套；本模块在其上叠加企业级约束：

- **重复键拒绝**：任何对象中出现重复键即解析失败；
- **深度限制**：默认 64 层，防 JSON 炸弹；
- **位置报错**：异常信息携带出错位置（近似），便于排障；
- **BOM 容错**：自动剥离 UTF-8 BOM。

序列化支持紧凑与美化两种模式，保证 ``parse(serialize(x)) == x``（key 顺序保留）。
"""

from __future__ import annotations

import json
from typing import Any, Dict, List, Optional, Union

# JSON 值类型别名（Python 3.9+ 兼容写法）
JsonValue = Union[None, bool, int, float, str, List[Any], Dict[str, Any]]

#: 默认最大嵌套深度（与 Kotlin 端一致）
DEFAULT_MAX_DEPTH = 64


class StrictJsonParseException(ValueError):
    """严格 JSON 解析失败。

    :param message: 错误描述。
    :param position: 大致出错位置（原始文本中的字符偏移），可为 None。
    """

    def __init__(self, message: str, position: Optional[int] = None) -> None:
        self.position = position
        suffix = f" (near offset {position})" if position is not None else ""
        super().__init__(f"{message}{suffix}")


class StrictJson:
    """严格 JSON 工具集（全部为静态方法）。"""

    @staticmethod
    def parse(text: str, max_depth: int = DEFAULT_MAX_DEPTH) -> JsonValue:
        """解析 JSON 文本。

        :param text: JSON 字符串。
        :param max_depth: 最大嵌套深度。
        :raises StrictJsonParseException: 非法 JSON / 重复键 / 超深。
        """
        if text is None:
            raise StrictJsonParseException("input must not be None")
        # 剥离 UTF-8 BOM
        if text.startswith("\ufeff"):
            text = text[1:]
        if not text.strip():
            raise StrictJsonParseException("empty input")

        def reject_duplicates(pairs):
            seen = set()
            for key, _ in pairs:
                if key in seen:
                    raise StrictJsonParseException(f"duplicate key {key!r}")
                seen.add(key)
            return dict(pairs)

        # json 模块原生不限制深度：先做快速深度检查再解码
        StrictJson._check_depth(text, max_depth)

        parser = json.JSONDecoder(object_pairs_hook=reject_duplicates)

        try:
            value = parser.decode(text)
        except StrictJsonParseException:
            raise
        except json.JSONDecodeError as exc:
            raise StrictJsonParseException(f"invalid JSON: {exc.msg}", exc.pos) from exc
        return value

    @staticmethod
    def _check_depth(text: str, max_depth: int) -> None:
        """粗粒度深度检查：扫描括号嵌套层级（忽略字符串字面量内的括号）。"""
        depth = 0
        in_string = False
        escape = False
        for index, ch in enumerate(text):
            if in_string:
                if escape:
                    escape = False
                elif ch == "\\":
                    escape = True
                elif ch == '"':
                    in_string = False
                continue
            if ch == '"':
                in_string = True
            elif ch in "{[":
                depth += 1
                if depth > max_depth:
                    raise StrictJsonParseException(
                        f"nesting depth exceeds limit {max_depth}", index
                    )
            elif ch in "}]":
                depth = max(0, depth - 1)

    @staticmethod
    def serialize(value: JsonValue, pretty: bool = False) -> str:
        """序列化为 JSON 文本。

        :param value: 可 JSON 化的值。
        :param pretty: True 时美化输出（2 空格缩进）。
        """
        if pretty:
            return json.dumps(value, ensure_ascii=False, indent=2)
        return json.dumps(value, ensure_ascii=False, separators=(",", ":"))

    @staticmethod
    def require_str(value: Any, field: str) -> str:
        """取出字符串字段；类型不符抛 :class:`StrictJsonParseException`。"""
        if not isinstance(value, str):
            raise StrictJsonParseException(f"field {field!r} must be a string")
        return value

    @staticmethod
    def require_bool(value: Any, field: str) -> bool:
        """取出布尔字段；类型不符抛 :class:`StrictJsonParseException`。"""
        if not isinstance(value, bool):
            raise StrictJsonParseException(f"field {field!r} must be a boolean")
        return value

    @staticmethod
    def optional_str(value: Any, field: str) -> Optional[str]:
        """取出可选字符串字段（None / 缺失返回 None）。"""
        if value is None:
            return None
        return StrictJson.require_str(value, field)

    @staticmethod
    def require_list(value: Any, field: str) -> List[Any]:
        """取出数组字段。"""
        if not isinstance(value, list):
            raise StrictJsonParseException(f"field {field!r} must be an array")
        return value
