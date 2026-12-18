"""内存版引擎端口（Python 单测用，语义与 Kotlin FakeEnginePort 一致）。"""

from __future__ import annotations

import threading
from typing import Dict, List, Optional, Set

from hot_engine_client.engine_port import HotEnginePort


class FakeEnginePort(HotEnginePort):
    """完整实现 :class:`HotEnginePort` 并支持故障注入。"""

    def __init__(self) -> None:
        self._versions: Dict[str, str] = {}
        self._loaded: Set[str] = set()
        self._lock = threading.RLock()
        self.load_count = 0
        self.reload_count = 0
        self.unload_count = 0
        self.call_count = 0
        self.fail_next_load: Optional[Exception] = None
        self.fail_next_reload: Optional[Exception] = None
        # 插件自述（体检模拟）
        self.business_description = "Coupon"
        self.self_version = "0.0.0"

    # ---------------- HotEnginePort ----------------

    def load_plugin(self, plugin_id: str, wasm_path: str) -> None:
        with self._lock:
            if self.fail_next_load is not None:
                err, self.fail_next_load = self.fail_next_load, None
                raise err
            self.load_count += 1
            self._versions[plugin_id] = wasm_path
            self._loaded.add(plugin_id)

    def reload_plugin(
        self,
        plugin_id: str,
        wasm_path: str,
        health_check_function: str = "health_check",
        health_check_input: bytes = b"",
    ) -> None:
        with self._lock:
            if self.fail_next_reload is not None:
                err, self.fail_next_reload = self.fail_next_reload, None
                raise err
            self.reload_count += 1
            self._versions[plugin_id] = wasm_path
            self._loaded.add(plugin_id)

    def call(self, plugin_id: str, function: str, input_data: bytes = b"") -> bytes:
        with self._lock:
            self.call_count += 1
            if plugin_id not in self._loaded:
                from hot_engine_client.errors import EngineException, ErrorCode

                raise EngineException(
                    ErrorCode.ENGINE_ERROR, f"not loaded: {plugin_id}"
                )
        if function == "BusinessDescription":
            return self.business_description.encode("utf-8")
        if function == "version":
            return self.self_version.encode("utf-8")
        if function == "health_check":
            return b"ok"
        return function.encode("utf-8")

    def unload_plugin(self, plugin_id: str) -> None:
        with self._lock:
            self.unload_count += 1
            self._loaded.discard(plugin_id)
            self._versions.pop(plugin_id, None)

    def contains(self, plugin_id: str) -> bool:
        return plugin_id in self._loaded

    def plugin_count(self) -> int:
        return len(self._loaded)

    def close(self) -> None:
        with self._lock:
            self._loaded.clear()
            self._versions.clear()

    # ---------------- 测试辅助 ----------------

    def version_path(self, plugin_id: str) -> Optional[str]:
        """当前记录的工件路径（断言用）。"""
        return self._versions.get(plugin_id)

    def loaded_ids(self) -> List[str]:
        return sorted(self._loaded)
