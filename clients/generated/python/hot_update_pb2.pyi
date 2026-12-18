from google.protobuf.internal import containers as _containers
from google.protobuf.internal import enum_type_wrapper as _enum_type_wrapper
from google.protobuf import descriptor as _descriptor
from google.protobuf import message as _message
from collections.abc import Iterable as _Iterable, Mapping as _Mapping
from typing import ClassVar as _ClassVar, Optional as _Optional, Union as _Union

DESCRIPTOR: _descriptor.FileDescriptor

class UpdatePolicy(int, metaclass=_enum_type_wrapper.EnumTypeWrapper):
    __slots__ = ()
    UPDATE_POLICY_UNSPECIFIED: _ClassVar[UpdatePolicy]
    AUTO_HOT_UPDATE: _ClassVar[UpdatePolicy]
    ONE_TIME_IMPORT: _ClassVar[UpdatePolicy]
    MANUAL: _ClassVar[UpdatePolicy]

class ChangeKind(int, metaclass=_enum_type_wrapper.EnumTypeWrapper):
    __slots__ = ()
    CHANGE_KIND_UNSPECIFIED: _ClassVar[ChangeKind]
    CHANGE_KIND_PATCH: _ClassVar[ChangeKind]
    CHANGE_KIND_MINOR: _ClassVar[ChangeKind]
    CHANGE_KIND_MAJOR: _ClassVar[ChangeKind]
UPDATE_POLICY_UNSPECIFIED: UpdatePolicy
AUTO_HOT_UPDATE: UpdatePolicy
ONE_TIME_IMPORT: UpdatePolicy
MANUAL: UpdatePolicy
CHANGE_KIND_UNSPECIFIED: ChangeKind
CHANGE_KIND_PATCH: ChangeKind
CHANGE_KIND_MINOR: ChangeKind
CHANGE_KIND_MAJOR: ChangeKind

class PluginEntry(_message.Message):
    __slots__ = ("plugin_id", "business", "policy", "patch_hot_update", "current_version", "installed_at_ms", "source_uri", "sha256", "history")
    PLUGIN_ID_FIELD_NUMBER: _ClassVar[int]
    BUSINESS_FIELD_NUMBER: _ClassVar[int]
    POLICY_FIELD_NUMBER: _ClassVar[int]
    PATCH_HOT_UPDATE_FIELD_NUMBER: _ClassVar[int]
    CURRENT_VERSION_FIELD_NUMBER: _ClassVar[int]
    INSTALLED_AT_MS_FIELD_NUMBER: _ClassVar[int]
    SOURCE_URI_FIELD_NUMBER: _ClassVar[int]
    SHA256_FIELD_NUMBER: _ClassVar[int]
    HISTORY_FIELD_NUMBER: _ClassVar[int]
    plugin_id: str
    business: str
    policy: UpdatePolicy
    patch_hot_update: bool
    current_version: str
    installed_at_ms: int
    source_uri: str
    sha256: str
    history: _containers.RepeatedCompositeFieldContainer[HistoryEvent]
    def __init__(self, plugin_id: _Optional[str] = ..., business: _Optional[str] = ..., policy: _Optional[_Union[UpdatePolicy, str]] = ..., patch_hot_update: bool = ..., current_version: _Optional[str] = ..., installed_at_ms: _Optional[int] = ..., source_uri: _Optional[str] = ..., sha256: _Optional[str] = ..., history: _Optional[_Iterable[_Union[HistoryEvent, _Mapping]]] = ...) -> None: ...

class HistoryEvent(_message.Message):
    __slots__ = ("action", "version", "at_ms", "detail")
    ACTION_FIELD_NUMBER: _ClassVar[int]
    VERSION_FIELD_NUMBER: _ClassVar[int]
    AT_MS_FIELD_NUMBER: _ClassVar[int]
    DETAIL_FIELD_NUMBER: _ClassVar[int]
    action: str
    version: str
    at_ms: int
    detail: str
    def __init__(self, action: _Optional[str] = ..., version: _Optional[str] = ..., at_ms: _Optional[int] = ..., detail: _Optional[str] = ...) -> None: ...

class PluginManifest(_message.Message):
    __slots__ = ("schema_version", "defaults", "plugins")
    SCHEMA_VERSION_FIELD_NUMBER: _ClassVar[int]
    DEFAULTS_FIELD_NUMBER: _ClassVar[int]
    PLUGINS_FIELD_NUMBER: _ClassVar[int]
    schema_version: int
    defaults: ManifestDefaults
    plugins: _containers.RepeatedCompositeFieldContainer[PluginEntry]
    def __init__(self, schema_version: _Optional[int] = ..., defaults: _Optional[_Union[ManifestDefaults, _Mapping]] = ..., plugins: _Optional[_Iterable[_Union[PluginEntry, _Mapping]]] = ...) -> None: ...

class ManifestDefaults(_message.Message):
    __slots__ = ("health_check_function", "version_function", "business_description_function")
    HEALTH_CHECK_FUNCTION_FIELD_NUMBER: _ClassVar[int]
    VERSION_FUNCTION_FIELD_NUMBER: _ClassVar[int]
    BUSINESS_DESCRIPTION_FUNCTION_FIELD_NUMBER: _ClassVar[int]
    health_check_function: str
    version_function: str
    business_description_function: str
    def __init__(self, health_check_function: _Optional[str] = ..., version_function: _Optional[str] = ..., business_description_function: _Optional[str] = ...) -> None: ...

class AvailableUpdate(_message.Message):
    __slots__ = ("plugin_id", "version", "source_uri", "sha256", "change_kind", "is_patch", "release_note")
    PLUGIN_ID_FIELD_NUMBER: _ClassVar[int]
    VERSION_FIELD_NUMBER: _ClassVar[int]
    SOURCE_URI_FIELD_NUMBER: _ClassVar[int]
    SHA256_FIELD_NUMBER: _ClassVar[int]
    CHANGE_KIND_FIELD_NUMBER: _ClassVar[int]
    IS_PATCH_FIELD_NUMBER: _ClassVar[int]
    RELEASE_NOTE_FIELD_NUMBER: _ClassVar[int]
    plugin_id: str
    version: str
    source_uri: str
    sha256: str
    change_kind: ChangeKind
    is_patch: bool
    release_note: str
    def __init__(self, plugin_id: _Optional[str] = ..., version: _Optional[str] = ..., source_uri: _Optional[str] = ..., sha256: _Optional[str] = ..., change_kind: _Optional[_Union[ChangeKind, str]] = ..., is_patch: bool = ..., release_note: _Optional[str] = ...) -> None: ...

class SyncOutcome(_message.Message):
    __slots__ = ("plugin_id", "version", "status", "reason")
    PLUGIN_ID_FIELD_NUMBER: _ClassVar[int]
    VERSION_FIELD_NUMBER: _ClassVar[int]
    STATUS_FIELD_NUMBER: _ClassVar[int]
    REASON_FIELD_NUMBER: _ClassVar[int]
    plugin_id: str
    version: str
    status: str
    reason: str
    def __init__(self, plugin_id: _Optional[str] = ..., version: _Optional[str] = ..., status: _Optional[str] = ..., reason: _Optional[str] = ...) -> None: ...

class GetManifestRequest(_message.Message):
    __slots__ = ("client_id",)
    CLIENT_ID_FIELD_NUMBER: _ClassVar[int]
    client_id: str
    def __init__(self, client_id: _Optional[str] = ...) -> None: ...

class GetManifestResponse(_message.Message):
    __slots__ = ("manifest", "server_time_ms")
    MANIFEST_FIELD_NUMBER: _ClassVar[int]
    SERVER_TIME_MS_FIELD_NUMBER: _ClassVar[int]
    manifest: PluginManifest
    server_time_ms: int
    def __init__(self, manifest: _Optional[_Union[PluginManifest, _Mapping]] = ..., server_time_ms: _Optional[int] = ...) -> None: ...

class CheckUpdatesRequest(_message.Message):
    __slots__ = ("client_id", "current_versions", "declared_plugin_ids")
    class CurrentVersionsEntry(_message.Message):
        __slots__ = ("key", "value")
        KEY_FIELD_NUMBER: _ClassVar[int]
        VALUE_FIELD_NUMBER: _ClassVar[int]
        key: str
        value: str
        def __init__(self, key: _Optional[str] = ..., value: _Optional[str] = ...) -> None: ...
    CLIENT_ID_FIELD_NUMBER: _ClassVar[int]
    CURRENT_VERSIONS_FIELD_NUMBER: _ClassVar[int]
    DECLARED_PLUGIN_IDS_FIELD_NUMBER: _ClassVar[int]
    client_id: str
    current_versions: _containers.ScalarMap[str, str]
    declared_plugin_ids: _containers.RepeatedScalarFieldContainer[str]
    def __init__(self, client_id: _Optional[str] = ..., current_versions: _Optional[_Mapping[str, str]] = ..., declared_plugin_ids: _Optional[_Iterable[str]] = ...) -> None: ...

class CheckUpdatesResponse(_message.Message):
    __slots__ = ("updates", "server_time_ms")
    UPDATES_FIELD_NUMBER: _ClassVar[int]
    SERVER_TIME_MS_FIELD_NUMBER: _ClassVar[int]
    updates: _containers.RepeatedCompositeFieldContainer[AvailableUpdate]
    server_time_ms: int
    def __init__(self, updates: _Optional[_Iterable[_Union[AvailableUpdate, _Mapping]]] = ..., server_time_ms: _Optional[int] = ...) -> None: ...

class DownloadPluginRequest(_message.Message):
    __slots__ = ("plugin_id", "version")
    PLUGIN_ID_FIELD_NUMBER: _ClassVar[int]
    VERSION_FIELD_NUMBER: _ClassVar[int]
    plugin_id: str
    version: str
    def __init__(self, plugin_id: _Optional[str] = ..., version: _Optional[str] = ...) -> None: ...

class PluginChunk(_message.Message):
    __slots__ = ("data", "total_size", "sha256")
    DATA_FIELD_NUMBER: _ClassVar[int]
    TOTAL_SIZE_FIELD_NUMBER: _ClassVar[int]
    SHA256_FIELD_NUMBER: _ClassVar[int]
    data: bytes
    total_size: int
    sha256: str
    def __init__(self, data: _Optional[bytes] = ..., total_size: _Optional[int] = ..., sha256: _Optional[str] = ...) -> None: ...

class ReportStatusRequest(_message.Message):
    __slots__ = ("client_id", "outcomes")
    CLIENT_ID_FIELD_NUMBER: _ClassVar[int]
    OUTCOMES_FIELD_NUMBER: _ClassVar[int]
    client_id: str
    outcomes: _containers.RepeatedCompositeFieldContainer[SyncOutcome]
    def __init__(self, client_id: _Optional[str] = ..., outcomes: _Optional[_Iterable[_Union[SyncOutcome, _Mapping]]] = ...) -> None: ...

class ReportStatusResponse(_message.Message):
    __slots__ = ("accepted", "message")
    ACCEPTED_FIELD_NUMBER: _ClassVar[int]
    MESSAGE_FIELD_NUMBER: _ClassVar[int]
    accepted: bool
    message: str
    def __init__(self, accepted: bool = ..., message: _Optional[str] = ...) -> None: ...
