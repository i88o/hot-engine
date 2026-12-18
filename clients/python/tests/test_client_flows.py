"""Python 消费端编排流程测试（与 Kotlin ClientFlowsTest 语义对齐）。

覆盖：
- declare（自动/一次性导入/手动）、重复声明拒绝、业务不匹配、校验和不匹配；
- sync 策略矩阵（AUTO / ONE_TIME_IMPORT + patchHotUpdate / MANUAL / 未声明跳过）；
- apply_patch 补丁闸门；declare_update 手动更新；
- boot 对账恢复、清单损坏恢复（.bak 回滚）、完整性校验；
- uninstall 与调用失败（卸载后 ENGINE_ERROR）。
"""

from __future__ import annotations

import hashlib
import pathlib
import sys
import tempfile
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))

from fake_port import FakeEnginePort  # noqa: E402

from hot_engine_client import (  # noqa: E402
    AvailableUpdate,
    DeclarationRequest,
    ErrorCode,
    HotUpdateClient,
    UpdatePolicy,
    UpdateRequest,
    UpdateResultStatus,
)
from hot_engine_client.errors import (  # noqa: E402
    BusinessMismatchException,
    ChecksumMismatchException,
    EngineException,
    HotUpdateClientException,
    VersionConflictException,
)


class ArrayFeed:
    """确定性更新订阅源（测试用）。"""

    def __init__(self, updates):
        self._updates = list(updates)

    def fetch_updates(self):
        return list(self._updates)


def make_client(td, port=None, boot=True):
    """构建客户端 + 注入 fake 引擎（root 由临时目录派生）。"""
    port = port or FakeEnginePort()
    client = HotUpdateClient(
        manifest_path=pathlib.Path(td) / "manifest.json",
        store_root=pathlib.Path(td) / "plugins",
        engine=port,
        options={},
    )
    if boot:
        client.boot()
    return client, port


class TestDeclare(unittest.TestCase):
    """declare 准入流程。"""

    def test_declare_auto(self):
        with tempfile.TemporaryDirectory() as td:
            client, port = make_client(td)
            entry = client.declare(
                DeclarationRequest(
                    plugin_id="coupon",
                    policy=UpdatePolicy.AUTO_HOT_UPDATE,
                    wasm_bytes=b"wasm-coupon-1.0.0",
                    version="1.0.0",
                    business="Coupon",
                )
            )
            self.assertEqual("1.0.0", entry.current_version)
            self.assertTrue(port.contains("coupon"))
            self.assertEqual("Coupon", entry.business)
            client.close()

    def test_declare_duplicate_rejected(self):
        with tempfile.TemporaryDirectory() as td:
            client, _ = make_client(td)
            client.declare(
                DeclarationRequest(
                    plugin_id="coupon",
                    policy=UpdatePolicy.AUTO_HOT_UPDATE,
                    wasm_bytes=b"aaa",
                    version="1.0.0",
                )
            )
            with self.assertRaises(HotUpdateClientException) as ctx:
                client.declare(
                    DeclarationRequest(
                        plugin_id="coupon",
                        policy=UpdatePolicy.AUTO_HOT_UPDATE,
                        wasm_bytes=b"bbb",
                        version="1.0.1",
                    )
                )
            self.assertEqual(ErrorCode.ALREADY_DECLARED, ctx.exception.code)
            client.close()

    def test_declare_business_mismatch(self):
        with tempfile.TemporaryDirectory() as td:
            port = FakeEnginePort()
            port.business_description = "Report"
            client, _ = make_client(td, port=port)
            with self.assertRaises(BusinessMismatchException):
                client.declare(
                    DeclarationRequest(
                        plugin_id="coupon",
                        policy=UpdatePolicy.AUTO_HOT_UPDATE,
                        wasm_bytes=b"aaa",
                        version="1.0.0",
                        business="Coupon",
                    )
                )
            client.close()

    def test_declare_checksum_mismatch(self):
        with tempfile.TemporaryDirectory() as td:
            client, _ = make_client(td)
            bad = hashlib.sha256(b"other").hexdigest()
            with self.assertRaises(ChecksumMismatchException):
                client.declare(
                    DeclarationRequest(
                        plugin_id="coupon",
                        policy=UpdatePolicy.AUTO_HOT_UPDATE,
                        wasm_bytes=b"aaa",
                        version="1.0.0",
                        expected_sha256=bad,
                    )
                )
            client.close()

    def test_declare_one_time_import_patch_flag(self):
        with tempfile.TemporaryDirectory() as td:
            client, _ = make_client(td)
            entry = client.declare(
                DeclarationRequest(
                    plugin_id="coupon",
                    policy=UpdatePolicy.ONE_TIME_IMPORT,
                    patch_hot_update=True,
                    wasm_bytes=b"aaa",
                    version="1.0.0",
                )
            )
            self.assertTrue(entry.patch_hot_update)
            client.close()

    def test_declare_manifest_persisted(self):
        with tempfile.TemporaryDirectory() as td:
            client, _ = make_client(td)
            client.declare(
                DeclarationRequest(
                    plugin_id="coupon",
                    policy=UpdatePolicy.ONE_TIME_IMPORT,
                    patch_hot_update=False,
                    wasm_bytes=b"aaa",
                    version="1.0.0",
                )
            )
            client.close()
            # 重新以全新引擎打开（模拟进程重启）→ boot 后条目仍在
            port2 = FakeEnginePort()
            client2, _ = make_client(td, port=port2)
            self.assertIsNotNone(client2.entry("coupon"))
            self.assertFalse(client2.entry("coupon").patch_hot_update)


class TestSync(unittest.TestCase):
    """sync 策略矩阵 + 未声明跳过。"""

    def _declare(self, client, policy, version):
        client.declare(
            DeclarationRequest(
                plugin_id="coupon",
                policy=policy,
                wasm_bytes=b"v1",
                version=version,
            )
        )

    def test_sync_auto_patch_applied(self):
        with tempfile.TemporaryDirectory() as td:
            client, _ = make_client(td)
            self._declare(client, UpdatePolicy.AUTO_HOT_UPDATE, "1.0.0")
            report = client.sync(
                ArrayFeed(
                    [AvailableUpdate(plugin_id="coupon", version="1.0.1", wasm_bytes=b"v2")]
                )
            )
            self.assertEqual(1, report.applied)
            self.assertEqual("1.0.1", client.entry("coupon").current_version)
            client.close()

    def test_sync_one_time_import_minor_skipped(self):
        with tempfile.TemporaryDirectory() as td:
            client, _ = make_client(td)
            self._declare(client, UpdatePolicy.ONE_TIME_IMPORT, "1.0.0")
            report = client.sync(
                ArrayFeed(
                    [AvailableUpdate(plugin_id="coupon", version="1.1.0", wasm_bytes=b"v2")]
                )
            )
            self.assertEqual(1, report.skipped)
            self.assertIs(UpdateResultStatus.SKIPPED, report.outcomes[0].status)
            self.assertIn("manual declaration", report.outcomes[0].reason)
            self.assertEqual("1.0.0", client.entry("coupon").current_version)
            client.close()

    def test_sync_unknown_plugin_rejected_not_declared(self):
        with tempfile.TemporaryDirectory() as td:
            client, _ = make_client(td)
            report = client.sync(
                ArrayFeed(
                    [AvailableUpdate(plugin_id="ghost", version="9.9.9", wasm_bytes=b"x")]
                )
            )
            self.assertEqual(1, report.not_declared)
            self.assertIs(UpdateResultStatus.NOT_DECLARED, report.outcomes[0].status)
            client.close()

    def test_sync_manual_patch_skipped(self):
        with tempfile.TemporaryDirectory() as td:
            client, _ = make_client(td)
            self._declare(client, UpdatePolicy.MANUAL, "1.0.0")
            report = client.sync(
                ArrayFeed(
                    [AvailableUpdate(plugin_id="coupon", version="1.0.1", wasm_bytes=b"v2")]
                )
            )
            self.assertEqual(1, report.skipped)
            self.assertIs(UpdateResultStatus.SKIPPED, report.outcomes[0].status)
            client.close()

    def test_sync_one_time_import_patch_disabled_skipped(self):
        with tempfile.TemporaryDirectory() as td:
            client, _ = make_client(td)
            client.declare(
                DeclarationRequest(
                    plugin_id="coupon",
                    policy=UpdatePolicy.ONE_TIME_IMPORT,
                    patch_hot_update=False,
                    wasm_bytes=b"v1",
                    version="1.0.0",
                )
            )
            report = client.sync(
                ArrayFeed(
                    [AvailableUpdate(plugin_id="coupon", version="1.0.1", wasm_bytes=b"v2")]
                )
            )
            self.assertEqual(1, report.skipped)
            self.assertEqual("1.0.0", client.entry("coupon").current_version)
            client.close()

    def test_sync_older_version_skipped_with_conflict(self):
        with tempfile.TemporaryDirectory() as td:
            client, _ = make_client(td)
            self._declare(client, UpdatePolicy.AUTO_HOT_UPDATE, "1.2.0")
            report = client.sync(
                ArrayFeed(
                    [AvailableUpdate(plugin_id="coupon", version="1.1.0", wasm_bytes=b"v1")]
                )
            )
            self.assertEqual(1, report.skipped)
            self.assertIs(UpdateResultStatus.SKIPPED, report.outcomes[0].status)
            self.assertIn("conflict", report.outcomes[0].reason.lower())
            self.assertEqual("1.2.0", client.entry("coupon").current_version)
            client.close()


class TestPatchAndUpdate(unittest.TestCase):
    """apply_patch 闸门 + declare_update。"""

    def test_apply_patch_on_one_time_import(self):
        with tempfile.TemporaryDirectory() as td:
            client, _ = make_client(td)
            client.declare(
                DeclarationRequest(
                    plugin_id="coupon",
                    policy=UpdatePolicy.ONE_TIME_IMPORT,
                    patch_hot_update=True,
                    wasm_bytes=b"v1",
                    version="1.0.0",
                )
            )
            client.apply_patch(
                plugin_id="coupon",
                wasm_bytes=b"v1-fix",
                to_version="1.0.1",
            )
            self.assertEqual("1.0.1", client.entry("coupon").current_version)
            client.close()

    def test_apply_patch_rejects_minor(self):
        with tempfile.TemporaryDirectory() as td:
            client, _ = make_client(td)
            client.declare(
                DeclarationRequest(
                    plugin_id="coupon",
                    policy=UpdatePolicy.ONE_TIME_IMPORT,
                    patch_hot_update=True,
                    wasm_bytes=b"v1",
                    version="1.0.0",
                )
            )
            with self.assertRaises(HotUpdateClientException) as ctx:
                client.apply_patch(plugin_id="coupon", wasm_bytes=b"v2", to_version="1.1.0")
            self.assertEqual(ErrorCode.NOT_A_PATCH, ctx.exception.code)
            client.close()

    def test_apply_patch_older_rejected(self):
        with tempfile.TemporaryDirectory() as td:
            client, _ = make_client(td)
            client.declare(
                DeclarationRequest(
                    plugin_id="coupon",
                    policy=UpdatePolicy.ONE_TIME_IMPORT,
                    wasm_bytes=b"v2",
                    version="1.1.0",
                )
            )
            with self.assertRaises(VersionConflictException):
                client.apply_patch(plugin_id="coupon", wasm_bytes=b"v1", to_version="1.0.1")
            client.close()

    def test_declare_update_manual(self):
        with tempfile.TemporaryDirectory() as td:
            client, _ = make_client(td)
            client.declare(
                DeclarationRequest(
                    plugin_id="coupon",
                    policy=UpdatePolicy.MANUAL,
                    wasm_bytes=b"v1",
                    version="1.0.0",
                )
            )
            entry = client.declare_update(
                UpdateRequest(plugin_id="coupon", wasm_bytes=b"v2", to_version="2.0.0")
            )
            self.assertEqual("2.0.0", entry.current_version)
            client.close()


class TestBootAndIntegrity(unittest.TestCase):
    """boot 对账、清单损坏恢复、完整性、卸载。"""

    def test_boot_reconciles_installed_plugins(self):
        with tempfile.TemporaryDirectory() as td:
            client, _ = make_client(td)
            client.declare(
                DeclarationRequest(
                    plugin_id="coupon",
                    policy=UpdatePolicy.AUTO_HOT_UPDATE,
                    wasm_bytes=b"v1",
                    version="1.0.0",
                )
            )
            client.close()

            port2 = FakeEnginePort()
            client2, _ = make_client(td, port=port2)
            report = client2.boot()
            self.assertEqual(["coupon"], report.plugins_restored)
            self.assertTrue(port2.contains("coupon"))
            client2.close()

    def test_boot_recovers_from_corrupt_manifest(self):
        with tempfile.TemporaryDirectory() as td:
            client, _ = make_client(td)
            client.declare(
                DeclarationRequest(
                    plugin_id="coupon",
                    policy=UpdatePolicy.AUTO_HOT_UPDATE,
                    wasm_bytes=b"v1",
                    version="1.0.0",
                )
            )
            client.close()

            root = pathlib.Path(td)
            manifest = root / "manifest.json"
            backup = root / "manifest.json.bak"
            backup.write_text(manifest.read_text(encoding="utf-8"), encoding="utf-8")
            manifest.write_text("{corrupt json!!", encoding="utf-8")

            port2 = FakeEnginePort()
            client2, _ = make_client(td, port=port2, boot=False)
            report = client2.boot()
            self.assertTrue(report.recovered_from_backup)
            self.assertEqual("1.0.0", client2.entry("coupon").current_version)
            self.assertTrue(port2.contains("coupon"))
            client2.close()

    def test_verify_integrity_detects_tamper(self):
        with tempfile.TemporaryDirectory() as td:
            client, _ = make_client(td)
            client.declare(
                DeclarationRequest(
                    plugin_id="coupon",
                    policy=UpdatePolicy.AUTO_HOT_UPDATE,
                    wasm_bytes=b"v1",
                    version="1.0.0",
                )
            )
            artifact = client.store.artifact_path("coupon", "1.0.0")
            artifact.write_bytes(b"tampered")
            issues = client.verify_integrity()
            self.assertEqual(1, len(issues))
            self.assertEqual("coupon", issues[0].plugin_id)
            self.assertIn("sha256", issues[0].issue)
            client.close()

    def test_uninstall(self):
        with tempfile.TemporaryDirectory() as td:
            client, port = make_client(td)
            client.declare(
                DeclarationRequest(
                    plugin_id="coupon",
                    policy=UpdatePolicy.AUTO_HOT_UPDATE,
                    wasm_bytes=b"v1",
                    version="1.0.0",
                )
            )
            client.uninstall("coupon")
            self.assertFalse(port.contains("coupon"))
            with self.assertRaises(EngineException):
                port.call("coupon", "version")
            client.close()


if __name__ == "__main__":
    unittest.main(verbosity=2)
