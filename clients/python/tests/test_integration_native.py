"""Python 消费端 × 真实 Rust 引擎集成测试（企业级 IT）。

前置条件（缺失则自动跳过）：
- ``target/release/libhot_engine_uniffi.so``（UniFFI Python 绑定 + cdylib）
- ``target/release/libhot_engine_cabi.so``（C ABI 兜底）
- ``examples/wasm-plugin/artifacts/{v1,v2,broken}.wasm``

覆盖：
- UniFFI 端口：load / call / reload / unload / contains / count；
- C ABI 端口（ctypes）：同一业务链路 + broken wasm 失败回滚；
- 端到端：declare(AUTO) → sync(patch 自动热更) → call 业务 → uninstall；
- 业务识别：BusinessDescription == "Coupon"。
"""

from __future__ import annotations

import ctypes
import os
import pathlib
import shutil
import sys
import tempfile
import unittest

_PY_CLIENT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(_PY_CLIENT))
sys.path.insert(0, str(_PY_CLIENT / "hot_engine_client"))
_GEN = _PY_CLIENT.parents[1] / "generated" / "python"
sys.path.insert(0, str(_GEN))

PROJECT_ROOT = _PY_CLIENT.parents[1]
TARGET_DIR = PROJECT_ROOT / "target" / "release"
ARTIFACTS = PROJECT_ROOT / "examples" / "wasm-plugin" / "artifacts"

UNIFFI_SO = TARGET_DIR / "libhot_engine_uniffi.so"
CABI_SO = TARGET_DIR / "libhot_engine_cabi.so"
V1 = ARTIFACTS / "v1.wasm"
V2 = ARTIFACTS / "v2.wasm"
BROKEN = ARTIFACTS / "broken.wasm"

HAVE_UNIFFI = UNIFFI_SO.exists()
HAVE_CABI = CABI_SO.exists()
HAVE_WASM = V1.exists() and V2.exists() and BROKEN.exists()

_REASON = []
if not HAVE_UNIFFI:
    _REASON.append(f"missing {UNIFFI_SO}")
if not HAVE_CABI:
    _REASON.append(f"missing {CABI_SO}")
if not HAVE_WASM:
    _REASON.append("missing wasm artifacts")


def _ensure_uniffi_importable() -> None:
    """确保 UniFFI 生成的 Python 模块可导入（cdylib 同目录）。"""
    if str(TARGET_DIR) not in sys.path:
        sys.path.insert(0, str(TARGET_DIR))
    if str(_GEN) not in sys.path:
        sys.path.insert(0, str(_GEN))
    os.environ.setdefault("LD_LIBRARY_PATH", str(TARGET_DIR))


@unittest.skipUnless(HAVE_UNIFFI and HAVE_WASM, "; ".join(_REASON))
class TestUniffiPortNative(unittest.TestCase):
    """UniFFI 端口 × 真实引擎。"""

    @classmethod
    def setUpClass(cls):
        _ensure_uniffi_importable()
        from hot_engine_client.engine_port import UniffiHotEnginePort

        cls.port = UniffiHotEnginePort()

    @classmethod
    def tearDownClass(cls):
        cls.port.close()

    def test_load_and_call_business(self):
        self.port.load_plugin("coupon", str(V1))
        self.assertTrue(self.port.contains("coupon"))
        self.assertEqual(1, self.port.plugin_count())
        self.assertEqual(b"Coupon", self.port.call("coupon", "BusinessDescription"))
        self.assertEqual(b"ok", self.port.call("coupon", "health_check"))
        self.assertNotEqual(b"", self.port.call("coupon", "version"))

    def test_hot_reload_and_rollback(self):
        self.port.load_plugin("coupon", str(V1))
        # 正常热更
        self.port.reload_plugin("coupon", str(V2))
        self.assertTrue(self.port.contains("coupon"))
        # broken wasm → 引擎应拒绝并保留旧版本
        from hot_engine_client.errors import EngineException

        with self.assertRaises(EngineException):
            self.port.reload_plugin("coupon", str(BROKEN))
        # 旧版本仍可用
        self.assertTrue(self.port.contains("coupon"))
        self.port.unload_plugin("coupon")
        self.assertFalse(self.port.contains("coupon"))

    def test_call_unknown_plugin_rejected(self):
        from hot_engine_client.errors import EngineException

        with self.assertRaises(EngineException):
            self.port.call("ghost", "version")


@unittest.skipUnless(HAVE_CABI and HAVE_WASM, "; ".join(_REASON))
class TestCabiPortNative(unittest.TestCase):
    """C ABI 端口（ctypes）× 真实引擎。"""

    @classmethod
    def setUpClass(cls):
        from hot_engine_client.engine_port import CabiHotEnginePort

        cls.port = CabiHotEnginePort(library_path=str(CABI_SO))

    @classmethod
    def tearDownClass(cls):
        cls.port.close()

    def test_full_business_flow(self):
        self.port.load_plugin("coupon", str(V1))
        self.assertEqual(b"Coupon", self.port.call("coupon", "BusinessDescription"))
        self.port.reload_plugin("coupon", str(V2))
        self.assertEqual(b"ok", self.port.call("coupon", "health_check"))
        self.port.unload_plugin("coupon")
        self.assertFalse(self.port.contains("coupon"))

    def test_broken_wasm_rejected(self):
        from hot_engine_client.errors import EngineException

        self.port.load_plugin("coupon", str(V1))
        with self.assertRaises(EngineException):
            self.port.load_plugin("coupon-bad", str(BROKEN))
        self.port.unload_plugin("coupon")


@unittest.skipUnless(HAVE_UNIFFI and HAVE_WASM, "; ".join(_REASON))
class TestClientEndToEnd(unittest.TestCase):
    """Python 客户端 × 真实引擎端到端（declare → sync 补丁热更 → 业务调用）。"""

    def test_declare_sync_patch_call(self):
        _ensure_uniffi_importable()
        from hot_engine_client.engine_port import UniffiHotEnginePort
        from hot_engine_client.client import HotUpdateClient
        from hot_engine_client.client_types import AvailableUpdate, DeclarationRequest
        from hot_engine_client.policy import UpdatePolicy

        with tempfile.TemporaryDirectory() as td:
            root = pathlib.Path(td)
            port = UniffiHotEnginePort()
            client = HotUpdateClient(
                manifest_path=root / "manifest.json",
                store_root=root / "plugins",
                engine=port,
            )
            client.boot()
            entry = client.declare(
                DeclarationRequest(
                    plugin_id="coupon",
                    policy=UpdatePolicy.AUTO_HOT_UPDATE,
                    wasm_source=str(V1),
                    version="1.0.0",
                    business="Coupon",
                )
            )
            self.assertEqual("1.0.0", entry.current_version)

            # 真实业务调用（wasm 内 BusinessDescription → Coupon）
            self.assertEqual(b"Coupon", port.call("coupon", "BusinessDescription"))

            # sync 推送 v1.0.1（非补丁语义按 SemVer 推断为 PATCH → 自动热更）
            report = client.sync(
                _StaticFeed([AvailableUpdate(plugin_id="coupon", version="1.0.1", wasm_source=str(V2))])
            )
            self.assertEqual(1, report.applied, report.to_dict())
            self.assertEqual("1.0.1", client.entry("coupon").current_version)
            # 热更后旧工件仍在（可回滚资产），当前工件为 v2 内容
            self.assertEqual(
                pathlib.Path(V2).read_bytes(),
                client.store.artifact_path("coupon", "1.0.1").read_bytes(),
            )
            client.uninstall("coupon")
            client.close()

    def test_declare_broken_wasm_rejected(self):
        _ensure_uniffi_importable()
        from hot_engine_client.engine_port import UniffiHotEnginePort
        from hot_engine_client.client import HotUpdateClient
        from hot_engine_client.client_types import DeclarationRequest
        from hot_engine_client.policy import UpdatePolicy
        from hot_engine_client.errors import HotUpdateClientException

        with tempfile.TemporaryDirectory() as td:
            root = pathlib.Path(td)
            client = HotUpdateClient(
                manifest_path=root / "manifest.json",
                store_root=root / "plugins",
                engine=UniffiHotEnginePort(),
            )
            client.boot()
            with self.assertRaises(HotUpdateClientException):
                client.declare(
                    DeclarationRequest(
                        plugin_id="broken",
                        policy=UpdatePolicy.AUTO_HOT_UPDATE,
                        wasm_source=str(BROKEN),
                        version="0.0.1",
                    )
                )
            client.close()


class _StaticFeed:
    """静态更新源。"""

    def __init__(self, updates):
        self._updates = list(updates)

    def fetch_updates(self):
        return list(self._updates)


if __name__ == "__main__":
    unittest.main(verbosity=2)
