
from hot_engine_uniffi import HotEngine

PLUGIN_ID = "rollback-test"

BASE_PATH = (
    r"D:\SourceCode\rust\hot-engine"
    r"\examples\wasm-plugin\artifacts"
)

V2_PATH = BASE_PATH + r"\v2.wasm"
BROKEN_PATH = BASE_PATH + r"\broken.wasm"


def get_version(engine):
    result = engine.call(
        PLUGIN_ID,
        "version",
        b"",
    )
    return result.decode("utf-8")


def main():
    engine = HotEngine()

    # 1. 加载正常版本 v2
    print("Loading v2...")
    engine.load_plugin(PLUGIN_ID, V2_PATH)

    version = get_version(engine)
    print("Current version:", version)

    assert version == "v2", "Initial plugin version should be v2"

    # 2. 尝试热更新到健康检查失败的 broken.wasm
    print("\nReloading to broken.wasm...")

    try:
        engine.reload_plugin(
            PLUGIN_ID,
            BROKEN_PATH,
            "health_check",
            b"",
        )
    except Exception as error:
        print("Reload failed as expected.")
        print("Error type:", type(error).__name__)
        print("Error:", error)
    else:
        raise AssertionError(
            "Reload should have failed, but it succeeded."
        )

    # 3. 检查旧版本是否仍然可用
    print("\nChecking current version after failed reload...")

    version = get_version(engine)
    print("Current version:", version)

    assert version == "v2", (
        "Rollback failed: expected v2, got " + version
    )

    # 4. 再次调用旧版本健康检查
    result = engine.call(
        PLUGIN_ID,
        "health_check",
        b"",
    )

    health = result.decode("utf-8")
    print("Health:", health)

    assert health == "healthy", (
        "Old plugin health check failed: " + health
    )

    print("\nPASS: Failed reload preserved the old generation.")


if __name__ == "__main__":
    main()
