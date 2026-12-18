"""gRPC 更新分发：客户端订阅源与服务端参考实现（Python 消费端）。

生产链路：``hot_update.proto`` 定义的 ``HotUpdateService``。
本模块提供：

- :class:`GrpcUpdateFeed`：把 ``CheckUpdates`` 响应适配为客户端
  :class:`UpdateFeed`（带分块下载 + SHA-256 校验）。
- :class:`JsonFileUpdateFeed` 在 ``feeds.py``（临时调试用）。

依赖按需导入：``pip install grpcio``（基础包不强制依赖）。
"""

from __future__ import annotations

import hashlib
from typing import List, Optional, Tuple

from .client_types import AvailableUpdate, UpdateFeed
from .errors import ErrorCode, FeedException

from pathlib import Path


def _import_grpc():
    """延迟导入 grpc（保持基础包零依赖）。"""
    try:
        import grpc  # noqa: PLC0415
        import hot_update_pb2
        import hot_update_pb2_grpc
    except ImportError as exc:
        raise FeedException(
            ErrorCode.FEED_ERROR,
            "grpc transport requires 'grpcio' package and generated stubs "
            f"(clients/generated/python on sys.path): {exc}",
        ) from exc
    return grpc, hot_update_pb2, hot_update_pb2_grpc


class GrpcUpdateFeed(UpdateFeed):
    """gRPC 更新订阅源（生产环境）。

    :param target: gRPC 服务地址（如 ``127.0.0.1:50051``）。
    :param client_id: 客户端标识。
    :param download_dir: 通过 DownloadPlugin 下载工件的落盘目录；
        None 时更新条目必须自带 source_uri / wasm_bytes。
    :param options: 传给 grpc.insecure_channel 的额外选项。
    """

    def __init__(
        self,
        target: str,
        client_id: str = "python-client",
        download_dir=None,
        options: Optional[list] = None,
    ) -> None:
        grpc, pb2, pb2_grpc = _import_grpc()
        self._grpc = grpc
        self._pb2 = pb2
        self._pb2_grpc = pb2_grpc
        self.target = target
        self.client_id = client_id
        self.download_dir = Path(download_dir) if download_dir is not None else None
        self._channel = grpc.insecure_channel(target, options=options or [])
        self._stub = pb2_grpc.HotUpdateServiceStub(self._channel)

    # --------------------------------------------------
    # UpdateFeed 实现
    # --------------------------------------------------

    def fetch_updates(self) -> List[AvailableUpdate]:
        """调用 CheckUpdates，并按需 DownloadPlugin 落盘。"""
        request = self._pb2.CheckUpdatesRequest(client_id=self.client_id)
        try:
            response = self._stub.CheckUpdates(request, timeout=10)
        except Exception as exc:  # grpc.RpcError 等
            raise FeedException(ErrorCode.FEED_ERROR, f"CheckUpdates failed: {exc}") from exc

        updates: List[AvailableUpdate] = []
        for item in response.updates:
            wasm_source: Optional[str] = item.source_uri or None
            wasm_bytes: Optional[bytes] = None

            # 服务端未给直链时走 DownloadPlugin 分块下载
            if wasm_source is None and self.download_dir is not None:
                wasm_source, wasm_bytes = self._download(item.plugin_id, item.version)

            updates.append(
                AvailableUpdate(
                    plugin_id=item.plugin_id,
                    version=item.version,
                    wasm_source=wasm_source,
                    wasm_bytes=wasm_bytes,
                    source_uri=item.source_uri or None,
                    sha256=item.sha256 or None,
                    is_patch=(item.change_kind == self._pb2.CHANGE_KIND_PATCH) or None,
                )
            )
        return updates

    def _download(self, plugin_id: str, version: str) -> Tuple[Optional[str], Optional[bytes]]:
        """分块下载工件到 download_dir，返回 (path, expected_bytes)。"""
        assert self.download_dir is not None
        target = self.download_dir / f"{plugin_id}-{version}.wasm"
        target.parent.mkdir(parents=True, exist_ok=True)

        chunks = []
        total = 0
        sha256 = ""
        try:
            stream = self._pb2_grpc.HotUpdateServiceStub(self._channel).DownloadPlugin(
                self._pb2.DownloadPluginRequest(plugin_id=plugin_id, version=version),
                timeout=60,
            )
            for chunk in stream:
                if chunk.total_size:
                    total = chunk.total_size
                if chunk.sha256:
                    sha256 = chunk.sha256
                chunks.append(chunk.data)
        except Exception as exc:
            raise FeedException(
                ErrorCode.FEED_ERROR, f"DownloadPlugin {plugin_id}@{version} failed: {exc}"
            ) from exc

        data = b"".join(chunks)
        if sha256:
            actual = hashlib.sha256(data).hexdigest()
            if actual != sha256:
                raise FeedException(
                    ErrorCode.FEED_ERROR,
                    f"downloaded artifact sha256 mismatch for {plugin_id}@{version}: "
                    f"expected={sha256} actual={actual}",
                )
        with open(target, "wb") as fh:
            fh.write(data)
        return str(target), data if sha256 else None

    # --------------------------------------------------
    # 其他 RPC（供调用方直用）
    # --------------------------------------------------

    def get_manifest(self) -> dict:
        """GetManifest：返回 dict 形式的服务端清单。"""
        response = self._stub.GetManifest(
            self._pb2.GetManifestRequest(client_id=self.client_id), timeout=10
        )
        manifest = response.manifest
        return {
            "schemaVersion": manifest.schema_version,
            "serverTimeMs": response.server_time_ms,
            "plugins": [
                {
                    "pluginId": entry.plugin_id,
                    "business": entry.business,
                    "policy": self._pb2.UpdatePolicy.Name(entry.policy),
                    "currentVersion": entry.current_version,
                    "sha256": entry.sha256,
                }
                for entry in manifest.plugins
            ],
        }

    def report_status(self, outcomes) -> bool:
        """ReportStatus：上报 sync 结果。``outcomes`` 为 SyncReport.outcomes。"""
        pb_outcomes = [
            self._pb2.SyncOutcome(
                plugin_id=o.plugin_id, version=o.version, status=o.status.value, reason=o.reason
            )
            for o in outcomes
        ]
        response = self._stub.ReportStatus(
            self._pb2.ReportStatusRequest(client_id=self.client_id, outcomes=pb_outcomes),
            timeout=10,
        )
        return response.accepted

    def close(self) -> None:
        self._channel.close()

    def __enter__(self) -> "GrpcUpdateFeed":
        return self

    def __exit__(self, exc_type, exc, tb) -> None:
        self.close()
