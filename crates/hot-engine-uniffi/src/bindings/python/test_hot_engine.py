
from hot_engine_uniffi import HotEngine

PLUGIN_ID = "test-plugin"

BASE_PATH = (
    r"D:\SourceCode\rust\hot-engine"
    r"\examples\wasm-plugin\artifacts"
)

V1_PATH = BASE_PATH + r"\v1.wasm"
V2_PATH = BASE_PATH + r"\v2.wasm"


def get_version(engine):
    result = engine.call(
        PLUGIN_ID,
        "version",
        b"",
    )
    return result.decode("utf-8")


def main():
    engine = HotEngine()

    # 1. 加载 v1
    print("Loading v1...")
    engine.load_plugin(PLUGIN_ID, V1_PATH)

    print("Current version:", get_version(engine))

    # 2. 热更新到 v2
    print("Reloading to v2...")
    engine.reload_plugin(
        PLUGIN_ID,
        V2_PATH,
        "health_check",
        b"",
    )

    print("Current version:", get_version(engine))

    # 3. 检查 v2 健康状态
    result = engine.call(
        PLUGIN_ID,
        "health_check",
        b"",
    )

    print("Health:", result.decode("utf-8"))


if __name__ == "__main__":
    main()
