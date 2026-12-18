"""Hot Engine 消费端 Python 包类型声明（.pyi 存根）。

本文件为 IDE / mypy / pyright 提供静态类型信息；
运行时实现见 ``hot_engine_client/*.py``，字段与 Kotlin / Java 端一致。
"""

from dataclasses import dataclass, field
from enum import Enum
from typing import Callable, List, Optional, Tuple

class ErrorCode(Enum):
    PLUGIN_ID_INVALID: str
    PLUGIN_VERSION_INVALID: str
    WASM_FILE_MISSING: str
    CHECKSUM_MISMATCH: str
    ALREADY_DECLARED: str
    NOT_DECLARED: str
    NOT_INSTALLED: str
    BUSINESS_MISMATCH: str
    HEALTH_CHECK_FAILED: str
    VERSION_CONFLICT: str
    NOT_A_PATCH: str
    MANIFEST_PARSE: str
    MANIFEST_RECOVERY_FAILED: str
    STORE_IO: str
    ENGINE_ERROR: str
    FEED_ERROR: str
    CONCURRENCY: str
    INTERNAL: str

class HotUpdateClientException(Exception):
    code: ErrorCode
    plugin_id: Optional[str]
    def __init__(
        self,
        code: ErrorCode,
        message: str,
        plugin_id: Optional[str] = None,
        cause: Optional[BaseException] = None,
    ) -> None: ...
    def __str__(self) -> str: ...

class ManifestParseException(HotUpdateClientException): ...
class ManifestRecoveryException(HotUpdateClientException): ...
class ChecksumMismatchException(HotUpdateClientException): ...
class NotDeclaredException(HotUpdateClientException): ...
class BusinessMismatchException(HotUpdateClientException): ...
class HealthCheckException(HotUpdateClientException): ...
class NotAPatchException(HotUpdateClientException): ...
class AlreadyDeclaredException(HotUpdateClientException): ...
class VersionConflictException(HotUpdateClientException): ...
class EngineException(HotUpdateClientException): ...
class FeedException(HotUpdateClientException): ...
class StoreIOException(HotUpdateClientException): ...

class ChangeKind(Enum):
    PATCH: str
    MINOR: str
    MAJOR: str

@dataclass(frozen=True)
class SemVer:
    major: int
    minor: int
    patch: int
    prerelease: Optional[str]
    build: Optional[str]
    @staticmethod
    def parse(text: str) -> SemVer: ...
    @staticmethod
    def is_valid(text: str) -> bool: ...
    def __lt__(self, other: object) -> bool: ...
    def __eq__(self, other: object) -> bool: ...
    def __hash__(self) -> int: ...
    def __str__(self) -> str: ...

def change_kind_from(old: str, new: str) -> ChangeKind: ...

class UpdatePolicy(Enum):
    AUTO_HOT_UPDATE: str
    ONE_TIME_IMPORT: str
    MANUAL: str
    @staticmethod
    def from_wire(value: str) -> UpdatePolicy: ...

@dataclass(frozen=True)
class PolicyDecision:
    auto_apply: bool
    reason: str

def allows_auto_apply(
    policy: UpdatePolicy,
    change_kind: Optional[ChangeKind],
    patch_hot_update: bool,
) -> PolicyDecision: ...

class StrictJson:
    @staticmethod
    def parse(text: str, max_depth: int = 64) -> object: ...
    @staticmethod
    def serialize(value: object, pretty: bool = False) -> str: ...
    @staticmethod
    def require_str(value: object, field_name: str) -> str: ...
    @staticmethod
    def require_bool(value: object, field_name: str) -> bool: ...
    @staticmethod
    def optional_str(value: object, field_name: str) -> Optional[str]: ...
    @staticmethod
    def require_list(value: object, field_name: str) -> list: ...

class Checksum:
    @staticmethod
    def of_bytes(data: bytes) -> str: ...
    @staticmethod
    def of_file(path) -> str: ...
    @staticmethod
    def verify(data: bytes, expected: Optional[str]) -> str: ...

class PluginStore:
    def __init__(self, root) -> None: ...
    def artifact_path(self, plugin_id: str, version: str) -> Path: ...
    def stage_bytes(self, data: bytes) -> Path: ...
    def install(self, staged: Path, plugin_id: str, version: str) -> Path: ...
    def install_bytes(self, data: bytes, plugin_id: str, version: str) -> Path: ...
    def installed_sha256(self, plugin_id: str, version: str) -> Optional[str]: ...
    def installed_versions(self, plugin_id: str) -> List[str]: ...
    def delete_artifact(self, plugin_id: str, version: str) -> None: ...
    def delete_all_versions(self, plugin_id: str) -> int: ...
    def quarantine(self, source: Path, reason: str) -> Optional[Path]: ...
    def purge_staging(self) -> int: ...

@dataclass
class ManifestDefaults:
    health_check_function: str
    version_function: str
    business_description_function: str

@dataclass
class HistoryEvent:
    action: str
    version: str
    at: int
    detail: Optional[str]

@dataclass
class PluginEntry:
    plugin_id: str
    business: str
    policy: UpdatePolicy
    patch_hot_update: bool
    current_version: str
    installed_at: int
    source_uri: Optional[str]
    sha256: Optional[str]
    history: List[HistoryEvent]

class PluginManifest:
    defaults: ManifestDefaults
    plugins: dict
    @staticmethod
    def parse(text: str) -> PluginManifest: ...
    def serialize(self, pretty: bool = True) -> str: ...
    def entry(self, plugin_id: str) -> Optional[PluginEntry]: ...

class HotEnginePort:
    def load_plugin(self, plugin_id: str, wasm_path: str) -> None: ...
    def reload_plugin(
        self,
        plugin_id: str,
        wasm_path: str,
        health_check_function: str = ...,
        health_check_input: bytes = ...,
    ) -> None: ...
    def call(self, plugin_id: str, function: str, input_data: bytes = ...) -> bytes: ...
    def unload_plugin(self, plugin_id: str) -> None: ...
    def contains(self, plugin_id: str) -> bool: ...
    def plugin_count(self) -> int: ...
    def close(self) -> None: ...

class UniffiHotEnginePort(HotEnginePort):
    def __init__(
        self,
        library_path: Optional[str] = None,
        module_dir: Optional[str] = None,
        module_name: str = "hot_engine_uniffi",
    ) -> None: ...

class CabiHotEnginePort(HotEnginePort):
    def __init__(self, library_path: Optional[str] = None) -> None: ...
    def abi_version(self) -> str: ...

class ChannelPreference(Enum):
    UNIFFI_FIRST: str
    CABI_ONLY: str

@dataclass
class EnginePortProvider:
    preference: ChannelPreference
    def create_preferred(
        self,
        library_path: Optional[str] = None,
        uniffi_module_dir: Optional[str] = None,
        preference: Optional[ChannelPreference] = None,
    ) -> Tuple[HotEnginePort, str]: ...

@dataclass
class DeclarationRequest:
    plugin_id: str
    policy: UpdatePolicy
    wasm_source: Optional[str]
    wasm_bytes: Optional[bytes]
    version: Optional[str]
    business: Optional[str]
    patch_hot_update: bool
    source_uri: Optional[str]
    expected_sha256: Optional[str]
    replace_existing: bool
    def validate(self) -> None: ...

@dataclass
class UpdateRequest:
    plugin_id: str
    wasm_source: Optional[str]
    wasm_bytes: Optional[bytes]
    to_version: Optional[str]
    business: Optional[str]
    source_uri: Optional[str]
    expected_sha256: Optional[str]
    def validate(self) -> None: ...

@dataclass
class AvailableUpdate:
    plugin_id: str
    version: str
    wasm_source: Optional[str]
    wasm_bytes: Optional[bytes]
    source_uri: Optional[str]
    sha256: Optional[str]
    is_patch: Optional[bool]

class UpdateResultStatus(Enum):
    APPLIED: str
    SKIPPED: str
    FAILED: str
    NOT_DECLARED: str

@dataclass
class UpdateOutcome:
    plugin_id: str
    version: str
    status: UpdateResultStatus
    reason: str

@dataclass
class SyncReport:
    total: int
    applied: int
    skipped: int
    failed: int
    not_declared: int
    outcomes: List[UpdateOutcome]

@dataclass
class BootReport:
    manifest_loaded: bool
    recovered_from_backup: bool
    quarantined: bool
    plugins_restored: List[str]
    restore_failures: List[dict]

@dataclass
class InspectionReport:
    business: Optional[str]
    version: Optional[str]
    health_ok: bool
    raw_version_output: Optional[str]
    detail: str

@dataclass
class IntegrityIssue:
    plugin_id: str
    version: str
    issue: str
    severity: str

class UpdateFeed:
    def fetch_updates(self) -> List[AvailableUpdate]: ...

class CallbackUpdateFeed(UpdateFeed):
    def __init__(self, provider: Callable[[], List[AvailableUpdate]]) -> None: ...

class JsonFileUpdateFeed(UpdateFeed):
    def __init__(self, path) -> None: ...

class HotUpdateClient:
    def __init__(self, manifest_path, store_root, engine: HotEnginePort, options: Optional[dict] = None) -> None: ...
    def boot(self) -> BootReport: ...
    def declare(self, request: DeclarationRequest) -> PluginEntry: ...
    def declare_update(self, request: UpdateRequest) -> PluginEntry: ...
    def apply_patch(
        self,
        plugin_id: str,
        wasm_source: Optional[str] = None,
        wasm_bytes: Optional[bytes] = None,
        to_version: Optional[str] = None,
        expected_sha256: Optional[str] = None,
        source_uri: Optional[str] = None,
    ) -> PluginEntry: ...
    def sync(self, feed: UpdateFeed) -> SyncReport: ...
    def inspect(
        self,
        wasm_source: Optional[str] = None,
        wasm_bytes: Optional[bytes] = None,
    ) -> InspectionReport: ...
    def entry(self, plugin_id: str) -> Optional[PluginEntry]: ...
    def entries(self) -> List[PluginEntry]: ...
    def verify_integrity(self) -> List[IntegrityIssue]: ...
    def uninstall(self, plugin_id: str, delete_files: bool = True) -> None: ...
    def persist_manifest(self) -> None: ...
    def close(self) -> None: ...
    def __enter__(self) -> HotUpdateClient: ...
    def __exit__(self, exc_type, exc, tb) -> None: ...

__version__: str
