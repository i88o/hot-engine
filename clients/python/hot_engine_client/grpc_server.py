"""gRPC 参考服务端（企业级集成测试 / 本地演示用）。

实现 ``HotUpdateService``（protos/hot_update.proto）：
- 从一个 JSON 仓库目录（``plugin_repo``）提供清单、更新检查与分块下载；
- 支持运行期 ``publish`` 注入新版本，模拟"发布修复补丁"。

生产部署请替换为真实分发服务，客户端不感知差异。

用法::

    python3 grpc_server.py --repo testdata/repo --port 50051
"""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
import threading
from concurrent import futures
from pathlib import Path
from typing import Dict, List, Tuple

# 让脚本可直接运行：加入生成桩目录
# clients/python/hot_engine_client/grpc_server.py → parents[2] = clients
_GEN = Path(__file__).resolve().parents[2] / "generated" / "python"
if str(_GEN) not in sys.path:
    sys.path.insert(0, str(_GEN))

import grpc  # noqa: E402

import hot_update_pb2 as pb2  # noqa: E402
import hot_update_pb2_grpc as pb2_grpc  # noqa: E402

_CHUNK = 256 * 1024  # 256 KiB 分块


class HotUpdateService(pb2_grpc.HotUpdateServiceServicer):
    """参考服务端：JSON 仓库驱动。

    仓库布局::

        <repo>/
          catalog.json        # [{pluginId, version, business, policy, file, sha256?, isPatch?}]
          wasm/<pluginId>/<version>.wasm
    """

    def __init__(self, repo: Path) -> None:
        self.repo = Path(repo)
        self._lock = threading.Lock()
        self._reload()

    def _reload(self) -> None:
        catalog_file = self.repo / "catalog.json"
        with open(catalog_file, "r", encoding="utf-8") as fh:
            self._catalog: List[dict] = json.load(fh)

    def _publish_one(self, entry: dict) -> None:
        """线程安全地发布一条更新（测试辅助）。"""
        with self._lock:
            self._catalog = [e for e in self._catalog if e["pluginId"] != entry["pluginId"]]
            self._catalog.append(entry)

    # --------------------------------------------------
    # HotUpdateService RPC
    # --------------------------------------------------

    def GetManifest(self, request, context):
        with self._lock:
            catalog = list(self._catalog)
        entries = []
        for item in catalog:
            policy_value = item.get("policy", "AUTO_HOT_UPDATE")
            entries.append(
                pb2.PluginEntry(
                    plugin_id=item["pluginId"],
                    business=item.get("business", ""),
                    policy=pb2.UpdatePolicy.Value(policy_value),
                    patch_hot_update=item.get("patchHotUpdate", True),
                    current_version=item["version"],
                    sha256=item.get("sha256", ""),
                    source_uri=item.get("sourceUri", ""),
                )
            )
        return pb2.GetManifestResponse(
            manifest=pb2.PluginManifest(
                schema_version=1,
                defaults=pb2.ManifestDefaults(
                    health_check_function="health_check",
                    version_function="version",
                    business_description_function="BusinessDescription",
                ),
                plugins=entries,
            ),
            server_time_ms=0,
        )

    def CheckUpdates(self, request, context):
        with self._lock:
            catalog = list(self._catalog)
        # 同一插件在仓库中保留多版本历史时，只推送最新版本。
        latest: Dict[str, dict] = {}
        for item in catalog:
            plugin_id = item["pluginId"]
            if plugin_id not in latest or _semver_key(item["version"]) > _semver_key(
                latest[plugin_id]["version"]
            ):
                latest[plugin_id] = item

        current = dict(request.current_versions)
        updates = []
        for plugin_id, item in latest.items():
            version = item["version"]
            # 客户端已安装相同版本 → 无更新
            if current.get(plugin_id) == version:
                continue
            updates.append(
                pb2.AvailableUpdate(
                    plugin_id=plugin_id,
                    version=version,
                    sha256=item.get("sha256", ""),
                    change_kind=pb2.CHANGE_KIND_PATCH if item.get("isPatch") else pb2.CHANGE_KIND_UNSPECIFIED,
                    release_note=item.get("releaseNote", ""),
                )
            )
        return pb2.CheckUpdatesResponse(updates=updates)

    def DownloadPlugin(self, request, context):
        """分块推送 Wasm 工件；首块携带总大小与 SHA-256。"""
        with self._lock:
            entry = next(
                (
                    e
                    for e in self._catalog
                    if e["pluginId"] == request.plugin_id and e["version"] == request.version
                ),
                None,
            )
        if entry is None:
            context.abort(grpc.StatusCode.NOT_FOUND, f"unknown plugin {request.plugin_id}@{request.version}")

        file_path = self.repo / entry["file"]
        if not file_path.exists():
            context.abort(grpc.StatusCode.INTERNAL, f"artifact missing: {entry['file']}")

        data = file_path.read_bytes()
        sha256 = entry.get("sha256") or hashlib.sha256(data).hexdigest()

        for offset in range(0, len(data), _CHUNK):
            chunk = pb2.PluginChunk(
                data=data[offset : offset + _CHUNK],
                total_size=len(data) if offset == 0 else 0,
                sha256=sha256 if offset == 0 else "",
            )
            yield chunk

    def ReportStatus(self, request, context):
        # 参考实现：仅记录到 stdout（生产应落库 / 告警）
        for outcome in request.outcomes:
            print(
                f"[report] client={request.client_id} {outcome.plugin_id}@{outcome.version} "
                f"status={outcome.status} reason={outcome.reason}",
                flush=True,
            )
        return pb2.ReportStatusResponse(accepted=True)


def serve(repo: str, port: int, workers: int = 8) -> grpc.Server:
    """启动参考服务端（阻塞前返回 server 供测试控制生命周期）。"""
    server = grpc.server(
        futures.ThreadPoolExecutor(max_workers=workers),
        options=[("grpc.max_receive_message_length", 32 * 1024 * 1024)],
    )
    pb2_grpc.add_HotUpdateServiceServicer_to_server(HotUpdateService(Path(repo)), server)
    server.add_insecure_port(f"127.0.0.1:{port}")
    server.start()
    return server


def _semver_key(version: str):
    """宽松 semver 排序键：'1.10.0' > '1.2.9'；解析失败时回退字符串比较。"""
    try:
        core = version.split("-", 1)[0].split("+", 1)[0]
        return (1, tuple(int(x) for x in core.split(".")))
    except (ValueError, AttributeError):
        return (0, ())


def main() -> None:
    parser = argparse.ArgumentParser(description="Hot Engine 参考更新分发服务")
    parser.add_argument("--repo", required=True, help="JSON 仓库目录")
    parser.add_argument("--port", type=int, default=50051)
    args = parser.parse_args()

    server = serve(args.repo, args.port)
    print(f"HotUpdateService listening on 127.0.0.1:{args.port} (repo={args.repo})", flush=True)
    server.wait_for_termination()


if __name__ == "__main__":
    main()
