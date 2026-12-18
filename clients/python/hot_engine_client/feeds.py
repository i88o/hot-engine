"""更新订阅源实现（Python 消费端）。

- :class:`JsonFileUpdateFeed`：普通 JSON 文件订阅源，**用于临时调试**
  （对应需求：``普通 json 用来临时调试``）。
- gRPC 订阅源（``protos/hot_update.proto`` 的 CheckUpdates）见
  ``feeds_grpc.py``；依赖 grpcio，按需安装，不在基础包强制引入。
"""

from __future__ import annotations

import json
from pathlib import Path
from typing import List, Optional

from .client_types import AvailableUpdate, UpdateFeed
from .errors import ErrorCode, FeedException, HotUpdateClientException
from .version import SemVer


class JsonFileUpdateFeed(UpdateFeed):
    """JSON 文件订阅源（临时调试用）。

    文件格式（数组或对象均可）::

        [
          {
            "pluginId": "coupon",
            "version": "1.0.1",
            "wasmSource": "wasm/coupon-1.0.1.wasm",
            "sourceUri": "file:///wasm/coupon-1.0.1.wasm",
            "sha256": "…",
            "isPatch": true
          }
        ]

    或::

        {"updates": [ … ]}
    """

    def __init__(self, path) -> None:
        """
        :param path: JSON 文件路径。
        """
        self.path = Path(path)

    def fetch_updates(self) -> List[AvailableUpdate]:
        try:
            text = self.path.read_text(encoding="utf-8")
        except OSError as exc:
            raise FeedException(ErrorCode.FEED_ERROR, f"cannot read feed {self.path}: {exc}") from exc

        try:
            root = json.loads(text)
        except json.JSONDecodeError as exc:
            raise FeedException(
                ErrorCode.FEED_ERROR, f"invalid feed JSON in {self.path}: {exc}"
            ) from exc

        if isinstance(root, dict):
            items = root.get("updates")
        else:
            items = root
        if not isinstance(items, list):
            raise FeedException(
                ErrorCode.FEED_ERROR, f"feed must be an array or {{\"updates\": [...]}}: {self.path}"
            )

        updates: List[AvailableUpdate] = []
        for index, item in enumerate(items):
            if not isinstance(item, dict):
                raise FeedException(
                    ErrorCode.FEED_ERROR, f"feed item #{index} must be an object"
                )
            plugin_id = item.get("pluginId")
            version = item.get("version")
            if not plugin_id or not version:
                raise FeedException(
                    ErrorCode.FEED_ERROR,
                    f"feed item #{index} requires pluginId and version",
                )
            if not SemVer.is_valid(str(version)):
                raise FeedException(
                    ErrorCode.FEED_ERROR, f"feed item #{index} has invalid version {version!r}"
                )

            wasm_bytes = item.get("wasmBytes")
            if isinstance(wasm_bytes, str):
                import base64

                try:
                    wasm_bytes = base64.b64decode(wasm_bytes)
                except Exception as exc:
                    raise FeedException(
                        ErrorCode.FEED_ERROR, f"feed item #{index} invalid base64 wasmBytes"
                    ) from exc

            is_patch = item.get("isPatch")
            if is_patch is not None and not isinstance(is_patch, bool):
                is_patch = None

            updates.append(
                AvailableUpdate(
                    plugin_id=str(plugin_id),
                    version=str(version),
                    wasm_source=item.get("wasmSource"),
                    wasm_bytes=wasm_bytes,
                    source_uri=item.get("sourceUri"),
                    sha256=item.get("sha256"),
                    is_patch=is_patch,
                )
            )
        return updates
