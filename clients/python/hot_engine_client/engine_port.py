"""引擎端口抽象与双通道实现（Python 消费端）。

需求锚点：**kt/py/java 都使用 UniFFI；C ABI 是单独兜底，优先使用 UniFFI。**

- :class:`UniffiHotEnginePort`：包装 UniFFI 生成的自包含绑定
  （``hot_engine_uniffi.py``，基于 ctypes，无需 PyO3）。
- :class:`CabiHotEnginePort`：通过 ctypes dlopen ``libhot_engine_cabi.so``
  直接调用稳定 C ABI（签名见 ``crates/hot-engine-cabi/include/hot_engine.h``）。
- :class:`EnginePortProvider`：通道选择器，``UNIFFI_FIRST``（默认）先探测
  UniFFI，失败自动降级 C ABI。
"""

from __future__ import annotations

import ctypes
import importlib
import os
import threading
from abc import ABC, abstractmethod
from dataclasses import dataclass
from enum import Enum
from pathlib import Path
from typing import Optional, Tuple

from .errors import EngineException, ErrorCode

# --------------------------------------------------
# 端口接口
# --------------------------------------------------


class HotEnginePort(ABC):
    """引擎端口抽象（三个实现共享同一方法集）。

    方法语义与 Rust facade 对齐；实现必须把底层错误转换为
    :class:`EngineException`（或其子类）。
    """

    @abstractmethod
    def load_plugin(self, plugin_id: str, wasm_path: str) -> None:
        """加载插件；重复加载抛 AlreadyExists 语义异常。"""

    @abstractmethod
    def reload_plugin(
        self,
        plugin_id: str,
        wasm_path: str,
        health_check_function: str = "health_check",
        health_check_input: bytes = b"",
    ) -> None:
        """热更新（先健康检查候选版本；失败旧版本继续服务）。"""

    @abstractmethod
    def call(self, plugin_id: str, function: str, input_data: bytes = b"") -> bytes:
        """调用插件导出函数，返回输出字节。"""

    @abstractmethod
    def unload_plugin(self, plugin_id: str) -> None:
        """卸载插件；不存在抛 NotFound 语义异常。"""

    @abstractmethod
    def contains(self, plugin_id: str) -> bool:
        """插件是否已注册。"""

    @abstractmethod
    def plugin_count(self) -> int:
        """已注册插件数量。"""

    @abstractmethod
    def close(self) -> None:
        """释放引擎资源（幂等）。"""


# --------------------------------------------------
# 错误码映射（UniFFI 与 C ABI 通用）
# --------------------------------------------------


def map_engine_error(channel: str, code: ErrorCode, message: str, plugin_id: Optional[str] = None) -> EngineException:
    """把底层错误包装为统一异常。"""
    return EngineException(code, f"[{channel}] {message}", plugin_id=plugin_id)


# --------------------------------------------------
# UniFFI 通道
# --------------------------------------------------


class UniffiHotEnginePort(HotEnginePort):
    """UniFFI 引擎端口（首选通道）。

    :param library_path: cdylib 路径或搜索目录。UniFFI 生成的
        ``hot_engine_uniffi.py`` 通过 ctypes 加载 ``libhot_engine_uniffi.so``。
    :param module_dir: 绑定模块所在目录（加入 sys.path 搜索）。
    :param module_name: 绑定模块名，默认 ``hot_engine_uniffi``。
    """

    def __init__(
        self,
        library_path: Optional[str] = None,
        module_dir: Optional[str] = None,
        module_name: str = "hot_engine_uniffi",
    ) -> None:
        self.module_name = module_name
        self.channel = "uniffi"

        if module_dir and os.path.isdir(module_dir) and module_dir not in os.sys.path:
            os.sys.path.insert(0, module_dir)

        # 通过环境变量或显式路径指定 cdylib 位置
        if library_path:
            resolved = Path(library_path)
            if resolved.is_dir():
                os.environ["HOT_ENGINE_UNIFFI_LIBRARY_PATH"] = str(resolved)
            else:
                os.environ["HOT_ENGINE_UNIFFI_LIBRARY_PATH"] = str(resolved)

        try:
            self._module = importlib.import_module(module_name)
        except (ImportError, OSError) as exc:
            raise map_engine_error("uniffi", ErrorCode.ENGINE_ERROR, f"cannot import {module_name}: {exc}") from exc

        try:
            self._engine = self._module.HotEngine()
        except Exception as exc:  # FfiError.RuntimeInitialization 等
            raise map_engine_error("uniffi", ErrorCode.ENGINE_ERROR, f"engine init failed: {exc}") from exc

    # UniFFI FfiError -> 消费端错误码
    def _translate(self, exc: Exception, plugin_id: Optional[str]) -> EngineException:
        name = type(exc).__name__
        variant = getattr(exc, "__class__", None)
        qualname = f"{variant.__module__}.{name}" if variant is not None else name
        # uniffi 生成的错误子类形如 FfiError.NotFound / FfiError.AlreadyExists ...
        if name in ("NotFound", "NotLoaded"):
            return map_engine_error("uniffi", ErrorCode.NOT_INSTALLED, str(exc), plugin_id)
        if name == "AlreadyExists":
            return map_engine_error("uniffi", ErrorCode.ALREADY_DECLARED, str(exc), plugin_id)
        if name == "HealthCheck":
            return map_engine_error("uniffi", ErrorCode.HEALTH_CHECK_FAILED, str(exc), plugin_id)
        if name == "InvalidInput":
            return map_engine_error("uniffi", ErrorCode.PLUGIN_ID_INVALID, str(exc), plugin_id)
        if name in ("RuntimeInitialization", "Engine"):
            return map_engine_error("uniffi", ErrorCode.ENGINE_ERROR, str(exc), plugin_id)
        return map_engine_error("uniffi", ErrorCode.ENGINE_ERROR, f"{qualname}: {exc}", plugin_id)

    def load_plugin(self, plugin_id: str, wasm_path: str) -> None:
        try:
            self._engine.load_plugin(plugin_id, str(wasm_path))
        except Exception as exc:
            raise self._translate(exc, plugin_id) from exc

    def reload_plugin(
        self,
        plugin_id: str,
        wasm_path: str,
        health_check_function: str = "health_check",
        health_check_input: bytes = b"",
    ) -> None:
        try:
            self._engine.reload_plugin(plugin_id, str(wasm_path), health_check_function, health_check_input)
        except Exception as exc:
            raise self._translate(exc, plugin_id) from exc

    def call(self, plugin_id: str, function: str, input_data: bytes = b"") -> bytes:
        try:
            output = self._engine.call(plugin_id, function, bytes(input_data))
            return bytes(output) if output is not None else b""
        except Exception as exc:
            raise self._translate(exc, plugin_id) from exc

    def unload_plugin(self, plugin_id: str) -> None:
        try:
            self._engine.unload_plugin(plugin_id)
        except Exception as exc:
            raise self._translate(exc, plugin_id) from exc

    def contains(self, plugin_id: str) -> bool:
        try:
            return bool(self._engine.contains(plugin_id))
        except Exception as exc:
            raise self._translate(exc, plugin_id) from exc

    def plugin_count(self) -> int:
        try:
            return int(self._engine.plugin_count())
        except Exception as exc:
            raise self._translate(exc, None) from exc

    def close(self) -> None:
        # UniFFI 对象由析构器释放；这里仅解引用。
        self._engine = None


# --------------------------------------------------
# C ABI 通道（兜底）
# --------------------------------------------------

# C ABI 错误码（与 include/hot_engine.h 保持一致）
_C_OK = 0
_C_ERR_NULL_ARG = -1
_C_ERR_INVALID_INPUT = -2
_C_ERR_ALREADY_EXISTS = -3
_C_ERR_NOT_FOUND = -4
_C_ERR_HEALTH_CHECK = -5
_C_ERR_RUNTIME = -6
_C_ERR_INTERNAL = -7

_C_CODE_MAP = {
    _C_ERR_NULL_ARG: ErrorCode.INTERNAL,
    _C_ERR_INVALID_INPUT: ErrorCode.PLUGIN_ID_INVALID,
    _C_ERR_ALREADY_EXISTS: ErrorCode.ALREADY_DECLARED,
    _C_ERR_NOT_FOUND: ErrorCode.NOT_INSTALLED,
    _C_ERR_HEALTH_CHECK: ErrorCode.HEALTH_CHECK_FAILED,
    _C_ERR_RUNTIME: ErrorCode.ENGINE_ERROR,
    _C_ERR_INTERNAL: ErrorCode.INTERNAL,
}


def _resolve_cdylib(library_path: Optional[str], name: str) -> str:
    """根据路径或目录解析 cdylib 绝对路径。"""
    candidates = []
    if library_path:
        p = Path(library_path)
        if p.is_file():
            return str(p)
        if p.is_dir():
            for prefix in ("lib", ""):
                for ext in (".so", ".dylib"):
                    candidates.append(p / f"{prefix}{name}{ext}")
                candidates.append(p / f"{name}.dll")
    else:
        for prefix in ("lib", ""):
            for ext in (".so", ".dylib"):
                candidates.append(Path(f"{prefix}{name}{ext}"))
        candidates.append(Path(f"{name}.dll"))
    for candidate in candidates:
        if candidate.exists():
            return str(candidate)
    searched = ", ".join(str(c) for c in candidates)
    raise map_engine_error("cabi", ErrorCode.ENGINE_ERROR, f"cdylib {name} not found (searched: {searched})")


class CabiHotEnginePort(HotEnginePort):
    """C ABI 引擎端口（兜底通道，ctypes 实现）。

    :param library_path: ``libhot_engine_cabi.so`` 路径或所在目录。
    """

    def __init__(self, library_path: Optional[str] = None) -> None:
        self.channel = "cabi"
        lib_path = _resolve_cdylib(library_path, "hot_engine_cabi")
        try:
            self._lib = ctypes.CDLL(lib_path)
        except OSError as exc:
            raise map_engine_error("cabi", ErrorCode.ENGINE_ERROR, f"dlopen {lib_path} failed: {exc}") from exc

        self._setup_prototypes()
        self._handle = ctypes.POINTER(_HotEngineC)()
        rc = self._lib.hot_engine_new(ctypes.byref(self._handle))
        if rc != _C_OK:
            raise map_engine_error(
                "cabi", _C_CODE_MAP.get(rc, ErrorCode.INTERNAL), f"hot_engine_new failed rc={rc}"
            )
        self._lock = threading.Lock()
        self._closed = False

    def _setup_prototypes(self) -> None:
        """声明 C ABI 函数签名（与 hot_engine.h 严格一致）。"""
        lib = self._lib
        HandleP = ctypes.POINTER(_HotEngineC)

        lib.hot_engine_new.argtypes = [ctypes.POINTER(HandleP)]
        lib.hot_engine_new.restype = ctypes.c_int32

        lib.hot_engine_free.argtypes = [HandleP]
        lib.hot_engine_free.restype = ctypes.c_int32

        lib.hot_engine_load.argtypes = [HandleP, ctypes.c_char_p, ctypes.c_char_p]
        lib.hot_engine_load.restype = ctypes.c_int32

        lib.hot_engine_reload.argtypes = [
            HandleP, ctypes.c_char_p, ctypes.c_char_p, ctypes.c_char_p,
            ctypes.c_char_p, ctypes.c_int64,
        ]
        lib.hot_engine_reload.restype = ctypes.c_int32

        lib.hot_engine_call.argtypes = [
            HandleP, ctypes.c_char_p, ctypes.c_char_p,
            ctypes.c_char_p, ctypes.c_int64,
            ctypes.POINTER(ctypes.POINTER(ctypes.c_uint8)), ctypes.POINTER(ctypes.c_int64),
        ]
        lib.hot_engine_call.restype = ctypes.c_int32

        lib.hot_engine_free_buffer.argtypes = [ctypes.POINTER(ctypes.c_uint8), ctypes.c_int64]
        lib.hot_engine_free_buffer.restype = ctypes.c_int32

        lib.hot_engine_unload.argtypes = [HandleP, ctypes.c_char_p]
        lib.hot_engine_unload.restype = ctypes.c_int32

        lib.hot_engine_contains.argtypes = [HandleP, ctypes.c_char_p]
        lib.hot_engine_contains.restype = ctypes.c_int32

        lib.hot_engine_count.argtypes = [HandleP]
        lib.hot_engine_count.restype = ctypes.c_int32

        lib.hot_engine_last_error.argtypes = [HandleP, ctypes.c_char_p, ctypes.c_int64]
        lib.hot_engine_last_error.restype = ctypes.c_int64

        lib.hot_engine_version.argtypes = []
        lib.hot_engine_version.restype = ctypes.c_char_p

    def _last_error(self) -> str:
        """读取 C ABI last_error 文本。"""
        size = 512
        buf = ctypes.create_string_buffer(size)
        written = self._lib.hot_engine_last_error(self._handle, buf, size)
        if written > size - 1:
            # 缓冲区过小，按返回值重试
            buf = ctypes.create_string_buffer(written + 1)
            self._lib.hot_engine_last_error(self._handle, buf, written + 1)
        return buf.value.decode("utf-8", "replace")

    def _raise(self, rc: int, plugin_id: Optional[str]) -> EngineException:
        detail = self._last_error() or f"rc={rc}"
        code = _C_CODE_MAP.get(rc, ErrorCode.INTERNAL)
        return map_engine_error("cabi", code, detail, plugin_id)

    def load_plugin(self, plugin_id: str, wasm_path: str) -> None:
        with self._lock:
            rc = self._lib.hot_engine_load(
                self._handle, plugin_id.encode("utf-8"), str(wasm_path).encode("utf-8")
            )
        if rc != _C_OK:
            raise self._raise(rc, plugin_id)

    def reload_plugin(
        self,
        plugin_id: str,
        wasm_path: str,
        health_check_function: str = "health_check",
        health_check_input: bytes = b"",
    ) -> None:
        data = bytes(health_check_input)
        with self._lock:
            rc = self._lib.hot_engine_reload(
                self._handle,
                plugin_id.encode("utf-8"),
                str(wasm_path).encode("utf-8"),
                health_check_function.encode("utf-8"),
                data,
                len(data),
            )
        if rc != _C_OK:
            raise self._raise(rc, plugin_id)

    def call(self, plugin_id: str, function: str, input_data: bytes = b"") -> bytes:
        data = bytes(input_data)
        out_ptr = ctypes.POINTER(ctypes.c_uint8)()
        out_len = ctypes.c_int64(0)
        with self._lock:
            rc = self._lib.hot_engine_call(
                self._handle,
                plugin_id.encode("utf-8"),
                function.encode("utf-8"),
                data,
                len(data),
                ctypes.byref(out_ptr),
                ctypes.byref(out_len),
            )
        if rc != _C_OK:
            raise self._raise(rc, plugin_id)
        try:
            length = out_len.value
            if length <= 0 or not out_ptr:
                return b""
            # 拷贝输出后立即释放引擎侧缓冲区
            raw = ctypes.string_at(out_ptr, length)
            return raw
        finally:
            self._lib.hot_engine_free_buffer(out_ptr, out_len.value)

    def unload_plugin(self, plugin_id: str) -> None:
        with self._lock:
            rc = self._lib.hot_engine_unload(self._handle, plugin_id.encode("utf-8"))
        if rc != _C_OK:
            raise self._raise(rc, plugin_id)

    def contains(self, plugin_id: str) -> bool:
        with self._lock:
            rc = self._lib.hot_engine_contains(self._handle, plugin_id.encode("utf-8"))
        if rc < 0:
            raise self._raise(rc, plugin_id)
        return rc == 1

    def plugin_count(self) -> int:
        with self._lock:
            rc = self._lib.hot_engine_count(self._handle)
        if rc < 0:
            raise self._raise(rc, None)
        return int(rc)

    def close(self) -> None:
        with self._lock:
            if not self._closed and self._handle:
                self._lib.hot_engine_free(self._handle)
                self._closed = True
            self._handle = ctypes.POINTER(_HotEngineC)()

    def abi_version(self) -> str:
        """返回 C ABI 版本字符串（诊断用）。"""
        raw = self._lib.hot_engine_version()
        return raw.decode("utf-8") if raw else ""


class _HotEngineC(ctypes.Structure):
    """C ABI 不透明句柄占位（仅用于类型声明，字段不可访问）。"""
    _fields_: list = []


# --------------------------------------------------
# 通道选择器
# --------------------------------------------------


class ChannelPreference(Enum):
    """引擎通道偏好。"""

    UNIFFI_FIRST = "UNIFFI_FIRST"
    CABI_ONLY = "CABI_ONLY"


@dataclass
class EnginePortProvider:
    """引擎通道选择器：UniFFI 优先，C ABI 兜底。"""

    preference: ChannelPreference = ChannelPreference.UNIFFI_FIRST

    def create_preferred(
        self,
        library_path: Optional[str] = None,
        uniffi_module_dir: Optional[str] = None,
        preference: Optional[ChannelPreference] = None,
    ) -> Tuple[HotEnginePort, str]:
        """创建引擎端口。

        :param library_path: 原生库路径/目录（UniFFI 与 C ABI 共用搜索位置）。
        :param uniffi_module_dir: UniFFI 绑定模块所在目录。
        :param preference: 通道偏好（默认实例配置 UNIFFI_FIRST）。
        :return: ``(port, channel)``，channel 为 ``"uniffi"`` 或 ``"cabi"``。
        :raises EngineException: 全部通道均不可用。
        """
        pref = preference or self.preference

        if pref is ChannelPreference.CABI_ONLY:
            return CabiHotEnginePort(library_path), "cabi"

        errors = []
        try:
            return UniffiHotEnginePort(library_path=library_path, module_dir=uniffi_module_dir), "uniffi"
        except Exception as exc:  # UniFFI 初始化失败 → 兜底 C ABI
            errors.append(f"uniffi: {exc}")

        try:
            return CabiHotEnginePort(library_path), "cabi"
        except Exception as exc:
            errors.append(f"cabi: {exc}")

        raise map_engine_error(
            "provider", ErrorCode.ENGINE_ERROR, "all engine channels unavailable: " + " | ".join(errors)
        )
