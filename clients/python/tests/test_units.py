"""Python 消费端基础组件单元测试。

覆盖：严格 JSON、SemVer、策略矩阵、PluginStore 原子安装与路径防护、清单往返。
"""

from __future__ import annotations

import pathlib
import sys
import tempfile
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))

from hot_engine_client import (  # noqa: E402
    ChangeKind,
    PluginEntry,
    PluginManifest,
    PluginStore,
    SemVer,
    StrictJson,
    UpdatePolicy,
    allows_auto_apply,
    change_kind_from,
)
from hot_engine_client.json_utils import StrictJsonParseException  # noqa: E402
from hot_engine_client.errors import (  # noqa: E402
    HotUpdateClientException,
    StoreIOException,
)


class TestStrictJson(unittest.TestCase):
    """严格 JSON 解析。"""

    def test_parse_roundtrip(self):
        text = '{"a": 1, "b": [true, null, "x\\u0041"], "c": {"d": 2.5}}'
        value = StrictJson.parse(text)
        self.assertEqual(value["a"], 1)
        self.assertEqual(value["b"][2], "xA")
        self.assertEqual(value["c"]["d"], 2.5)

    def test_duplicate_keys_rejected(self):
        with self.assertRaises(StrictJsonParseException):
            StrictJson.parse('{"a":1,"a":2}')

    def test_depth_limit(self):
        deep = "[" * 65 + "]" * 65
        with self.assertRaises(StrictJsonParseException):
            StrictJson.parse(deep)
        ok = "[" * 60 + "]" * 60
        StrictJson.parse(ok)

    def test_bom_handled(self):
        self.assertEqual(StrictJson.parse('\ufeff{"a":1}')["a"], 1)

    def test_trailing_garbage_rejected(self):
        with self.assertRaises(StrictJsonParseException):
            StrictJson.parse('{"a":1} trash')


class TestSemVer(unittest.TestCase):
    """SemVer 2.0.0 解析与比较。"""

    def test_ordering(self):
        self.assertLess(SemVer.parse("1.2.3"), SemVer.parse("1.10.0"))
        self.assertLess(SemVer.parse("1.0.0-rc.1"), SemVer.parse("1.0.0"))
        self.assertLess(SemVer.parse("1.0.0-alpha"), SemVer.parse("1.0.0-alpha.1"))
        self.assertEqual(SemVer.parse("2.0.0"), SemVer.parse("2.0.0"))

    def test_invalid(self):
        with self.assertRaises(Exception):
            SemVer.parse("1.2")
        with self.assertRaises(Exception):
            SemVer.parse("01.2.3")
        with self.assertRaises(Exception):
            SemVer.parse("not-a-version")
        self.assertFalse(SemVer.is_valid("not-a-version"))

    def test_change_kind(self):
        self.assertEqual(ChangeKind.PATCH, change_kind_from("1.2.3", "1.2.4"))
        self.assertEqual(ChangeKind.MINOR, change_kind_from("1.2.3", "1.3.0"))
        self.assertEqual(ChangeKind.MAJOR, change_kind_from("1.2.3", "2.0.0"))


class TestPolicy(unittest.TestCase):
    """策略矩阵（与 Kotlin PolicyTest 对齐）。"""

    def _decision(self, policy, kind, patch_flag):
        return allows_auto_apply(policy, kind, patch_flag)

    def test_matrix(self):
        cases = [
            # (policy, kind, patchHotUpdate, autoApply)
            (UpdatePolicy.AUTO_HOT_UPDATE, ChangeKind.PATCH, True, True),
            (UpdatePolicy.AUTO_HOT_UPDATE, ChangeKind.MINOR, True, True),
            (UpdatePolicy.AUTO_HOT_UPDATE, ChangeKind.MAJOR, True, True),
            (UpdatePolicy.ONE_TIME_IMPORT, ChangeKind.PATCH, True, True),
            (UpdatePolicy.ONE_TIME_IMPORT, ChangeKind.PATCH, False, False),
            (UpdatePolicy.ONE_TIME_IMPORT, ChangeKind.MINOR, True, False),
            (UpdatePolicy.ONE_TIME_IMPORT, ChangeKind.MAJOR, True, False),
            (UpdatePolicy.MANUAL, ChangeKind.PATCH, True, False),
            (UpdatePolicy.MANUAL, ChangeKind.MINOR, True, False),
            (UpdatePolicy.MANUAL, ChangeKind.MAJOR, True, False),
        ]
        for policy, kind, flag, expect in cases:
            with self.subTest(policy=policy, kind=kind, patch=flag):
                self.assertEqual(expect, self._decision(policy, kind, flag).auto_apply)


class TestPluginStore(unittest.TestCase):
    """工件仓库：原子安装、校验和、路径防护。"""

    def test_install_and_versions(self):
        with tempfile.TemporaryDirectory() as td:
            store = PluginStore(pathlib.Path(td))
            path = store.install_bytes(b"wasm-bytes", "coupon", "1.0.0")
            self.assertTrue(path.exists())
            self.assertEqual(["1.0.0"], store.installed_versions("coupon"))
            self.assertEqual(
                "7db53183cb05feb146262096c5622eb295fe8cdc909dcdcbad8fadb89b6898f7",
                store.installed_sha256("coupon", "1.0.0"),
            )

    def test_invalid_id_rejected(self):
        with tempfile.TemporaryDirectory() as td:
            store = PluginStore(pathlib.Path(td))
            for bad in ["../evil", "a/b", "", ".hidden", "a" * 65]:
                with self.assertRaises((HotUpdateClientException, StoreIOException)):
                    store.install_bytes(b"x", bad, "1.0.0")

    def test_invalid_version_rejected(self):
        with tempfile.TemporaryDirectory() as td:
            store = PluginStore(pathlib.Path(td))
            for bad in ["../../etc/passwd", "1.0", "v..1", "a" * 33]:
                with self.assertRaises((HotUpdateClientException, StoreIOException)):
                    store.install_bytes(b"x", "ok", bad)

    def test_delete_all_versions(self):
        with tempfile.TemporaryDirectory() as td:
            store = PluginStore(pathlib.Path(td))
            store.install_bytes(b"a", "coupon", "1.0.0")
            store.install_bytes(b"b", "coupon", "1.0.1")
            store.delete_all_versions("coupon")
            self.assertEqual([], store.installed_versions("coupon"))


class TestManifest(unittest.TestCase):
    """清单解析 / 序列化 / 校验。"""

    def _entry(self, plugin_id="coupon", policy=UpdatePolicy.AUTO_HOT_UPDATE):
        return PluginEntry(
            plugin_id=plugin_id,
            business="Coupon",
            policy=policy,
            patch_hot_update=True,
            current_version="1.0.0",
            installed_at=1700000000000,
            source_uri=None,
            sha256="ab" * 32,
            history=[],
        )

    def test_roundtrip(self):
        manifest = PluginManifest()
        manifest.put(self._entry())
        manifest.put(self._entry("report", UpdatePolicy.ONE_TIME_IMPORT))
        text = manifest.serialize()
        parsed = PluginManifest.parse(text)
        self.assertEqual(UpdatePolicy.AUTO_HOT_UPDATE, parsed.entry("coupon").policy)
        self.assertEqual(UpdatePolicy.ONE_TIME_IMPORT, parsed.entry("report").policy)
        self.assertEqual(2, len(parsed.plugins))

    def test_schema_version_enforced(self):
        with self.assertRaises(Exception):
            PluginManifest.parse('{"schemaVersion": 999, "plugins": []}')
        with self.assertRaises(Exception):
            PluginManifest.parse('{"plugins": []}')

    def test_unknown_policy_rejected(self):
        with self.assertRaises(Exception):
            PluginManifest.parse(
                '{"schemaVersion":1,"plugins":[{"pluginId":"x","business":null,'
                '"policy":"SUPER_AUTO","patchHotUpdate":true,"currentVersion":"1.0.0",'
                '"installedAt":0,"sourceUri":null,"sha256":null,"history":[]}]}'
            )


if __name__ == "__main__":
    unittest.main(verbosity=2)
