"""Python gRPC 传输端到端测试：GrpcUpdateFeed ↔ 参考服务端。

覆盖：CheckUpdates / DownloadPlugin（分块 + SHA-256）/ GetManifest / ReportStatus，
并验证与 JSON 仓库驱动的服务端语义一致。
"""

from __future__ import annotations

import hashlib
import json
import pathlib
import shutil
import sys
import tempfile
import time
import unittest

_PY_CLIENT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(_PY_CLIENT))
sys.path.insert(0, str(_PY_CLIENT / "hot_engine_client"))
_GEN = _PY_CLIENT.parents[1] / "generated" / "python"
sys.path.insert(0, str(_GEN))

try:
    import grpc  # noqa: F401
except ImportError:
    grpc = None

from hot_engine_client.feeds_grpc import GrpcUpdateFeed  # noqa: E402


def _sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _prepare_repo(root: pathlib.Path) -> pathlib.Path:
    """构造测试仓库：catalog.json + wasm/。"""
    artifacts = _PY_CLIENT.parents[1] / "examples" / "wasm-plugin" / "artifacts"
    v1 = artifacts / "v1.wasm"
    v2 = artifacts / "v2.wasm"
    if not (v1.exists() and v2.exists()):
        # 无真实 wasm 时用合成内容
        v1 = v2 = None

    repo = root / "repo"
    wasm_dir = repo / "wasm"
    wasm_dir.mkdir(parents=True, exist_ok=True)

    if v1 is not None:
        shutil.copy2(v1, wasm_dir / "coupon-1.0.0.wasm")
        shutil.copy2(v2, wasm_dir / "coupon-1.0.1.wasm")
        coupon0 = (wasm_dir / "coupon-1.0.0.wasm").read_bytes()
        coupon1 = (wasm_dir / "coupon-1.0.1.wasm").read_bytes()
    else:
        coupon0, coupon1 = b"synthetic-v1", b"synthetic-v2"
        (wasm_dir / "coupon-1.0.0.wasm").write_bytes(coupon0)
        (wasm_dir / "coupon-1.0.1.wasm").write_bytes(coupon1)

    catalog = [
        {
            "pluginId": "coupon",
            "version": "1.0.0",
            "business": "Coupon",
            "policy": "AUTO_HOT_UPDATE",
            "file": "wasm/coupon-1.0.0.wasm",
            "sha256": _sha256(coupon0),
        },
        {
            "pluginId": "coupon",
            "version": "1.0.1",
            "business": "Coupon",
            "policy": "AUTO_HOT_UPDATE",
            "file": "wasm/coupon-1.0.1.wasm",
            "sha256": _sha256(coupon1),
            "isPatch": True,
            "releaseNote": "fix: coupon rounding",
        },
        {
            "pluginId": "report",
            "version": "2.1.0",
            "business": "Report",
            "policy": "ONE_TIME_IMPORT",
            "file": "wasm/coupon-1.0.0.wasm",
            "sha256": _sha256(coupon0),
        },
    ]
    (repo / "catalog.json").write_text(json.dumps(catalog), encoding="utf-8")
    return repo


@unittest.skipIf(grpc is None, "grpcio not installed")
class TestGrpcTransport(unittest.TestCase):
    """Python 客户端 ↔ Python 参考服务端。"""

    def setUp(self):
        from hot_engine_client.grpc_server import serve

        self._tmp = tempfile.TemporaryDirectory()
        self.repo = _prepare_repo(pathlib.Path(self._tmp.name))
        self.port = self._free_port()
        self.server = serve(str(self.repo), self.port)
        # 等端口就绪
        deadline = time.time() + 15
        while time.time() < deadline:
            try:
                import socket

                s = socket.create_connection(("127.0.0.1", self.port), timeout=1)
                s.close()
                break
            except OSError:
                time.sleep(0.2)
        else:
            self.fail("grpc server did not start")

    def tearDown(self):
        self.server.stop(grace=1)
        self._tmp.cleanup()

    def test_check_updates_download_report(self):
        download_dir = pathlib.Path(self._tmp.name) / "downloads"
        with GrpcUpdateFeed(
            target=f"127.0.0.1:{self.port}",
            client_id="python-it",
            download_dir=download_dir,
        ) as feed:
            updates = feed.fetch_updates()
            # 未传 current_versions → 全量目录返回
            self.assertGreaterEqual(len(updates), 3)

            patch = next(u for u in updates if u.plugin_id == "coupon" and u.version == "1.0.1")
            self.assertTrue(patch.is_patch)
            self.assertIsNotNone(patch.wasm_bytes)
            self.assertEqual(_sha256(patch.wasm_bytes), patch.sha256)
            downloaded = pathlib.Path(patch.wasm_source)
            self.assertTrue(downloaded.exists())

            manifest = feed.get_manifest()
            self.assertEqual(1, manifest["schemaVersion"])
            self.assertGreaterEqual(len(manifest["plugins"]), 3)

            accepted = feed.report_status(
                [
                    type("O", (), {"plugin_id": "coupon", "version": "1.0.1", "status": type("S", (), {"value": "APPLIED"}), "reason": ""})()
                ]
            )
            self.assertTrue(accepted)

    def test_sha256_mismatch_rejected(self):
        """服务端目录声明错误校验和 → 客户端下载校验拒绝。"""
        import json as jsonlib

        catalog_file = self.repo / "catalog.json"
        catalog = jsonlib.loads(catalog_file.read_text(encoding="utf-8"))
        for item in catalog:
            if item["version"] == "1.0.1":
                item["sha256"] = "0" * 64
        catalog_file.write_text(jsonlib.dumps(catalog), encoding="utf-8")
        # 参考服务端启动时缓存目录 → 重启以加载篡改后的目录
        self.server.stop(grace=0)
        from hot_engine_client.grpc_server import serve

        self.server = serve(str(self.repo), self.port)

        from hot_engine_client.errors import FeedException

        with GrpcUpdateFeed(
            target=f"127.0.0.1:{self.port}",
            client_id="python-it",
            download_dir=pathlib.Path(self._tmp.name) / "dl2",
        ) as feed:
            with self.assertRaises(FeedException):
                feed.fetch_updates()

    @staticmethod
    def _free_port() -> int:
        import socket

        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            return s.getsockname()[1]


if __name__ == "__main__":
    unittest.main(verbosity=2)
