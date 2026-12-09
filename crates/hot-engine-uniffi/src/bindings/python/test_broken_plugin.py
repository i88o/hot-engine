
from hot_engine_uniffi import HotEngine

PLUGIN_ID = "broken-test"

BROKEN_PATH = (
    r"D:\SourceCode\rust\hot-engine"
    r"\examples\wasm-plugin\artifacts\broken.wasm"
)


def main():
    engine = HotEngine()

    # 1. 尝试加载 broken.wasm
    print("Loading broken.wasm...")
    engine.load_plugin(PLUGIN_ID, BROKEN_PATH)
    print("Plugin loaded successfully.")

    # 2. 实际调用健康检查
    print("Calling health_check...")

    try:
        result = engine.call(
            PLUGIN_ID,
            "health_check",
            b"",
        )
    except Exception as error:
        print("Health check failed as expected.")
        print("Error type:", type(error).__name__)
        print("Error:", error)
    else:
        print("UNEXPECTED: health_check succeeded.")
        print("Result:", result.decode("utf-8"))


if __name__ == "__main__":
    main()
