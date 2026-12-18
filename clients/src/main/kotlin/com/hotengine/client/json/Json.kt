package com.hotengine.client.json

/**
 * 极简、零依赖、严格模式的 JSON 实现。
 *
 * 为什么不用第三方库：
 * 1. 客户端可能运行在 Android / JVM / 嵌入式环境，尽量减少依赖；
 * 2. 清单文件是企业资产，解析必须严格（拒绝重复键、拒绝尾随内容、限制嵌套深度），
 *    并给出精确的错误位置，方便运维排障。
 *
 * 支持：对象、数组、字符串（含 \uXXXX 与代理对）、数字、布尔、null。
 * 数字以原始文本保存，避免浮点精度丢失；写出时支持紧凑与缩进两种格式。
 */
sealed interface JsonValue {

    /** null 字面量。 */
    data object Null : JsonValue

    /** 布尔字面量。 */
    data class Bool(val value: Boolean) : JsonValue

    /** 数字字面量（保留原始文本）。 */
    data class Number(val raw: String) : JsonValue {
        fun toLong(): Long = raw.toLong()
        fun toInt(): Int = raw.toInt()
        fun toDouble(): Double = raw.toDouble()
    }

    /** 字符串字面量。 */
    data class Str(val value: String) : JsonValue

    /** 数组。 */
    data class Arr(val items: MutableList<JsonValue>) : JsonValue, Iterable<JsonValue> {
        override fun iterator(): Iterator<JsonValue> = items.iterator()
        val size: Int get() = items.size
        operator fun get(index: Int): JsonValue = items[index]
    }

    /** 对象（保持键的插入顺序）。 */
    data class Obj(val fields: LinkedHashMap<String, JsonValue>) : JsonValue,
        Iterable<Map.Entry<String, JsonValue>> {

        override fun iterator(): Iterator<Map.Entry<String, JsonValue>> = fields.entries.iterator()

        operator fun get(key: String): JsonValue? = fields[key]

        val size: Int get() = fields.size

        fun containsKey(key: String): Boolean = fields.containsKey(key)
    }

    companion object {
        fun of(value: String): Str = Str(value)
        fun of(value: Boolean): Bool = Bool(value)
        fun of(value: Long): Number = Number(value.toString())
        fun of(value: Int): Number = Number(value.toString())
        fun array(items: List<JsonValue>): Arr = Arr(ArrayList(items))
        fun obj(fields: Map<String, JsonValue>): Obj = Obj(LinkedHashMap(fields))
    }
}

/** JSON 解析失败。 [position] 为出错字符在原文中的下标（0 起）。 */
class JsonParseException(message: String, val position: Int) :
    RuntimeException("$message (at position $position)")

object Json {

    private const val EOF = '\u0000'

    /** 最大嵌套深度，防御 JSON 炸弹。 */
    const val DEFAULT_MAX_DEPTH: Int = 64

    // --------------------------------------------------
    // 解析
    // --------------------------------------------------

    /**
     * 解析 JSON 文本。
     *
     * 严格模式：
     * - 允许并跳过 UTF-8 BOM；
     * - 拒绝重复键；
     * - 拒绝尾随内容；
     * - 超过 [maxDepth] 层嵌套直接拒绝。
     */
    @JvmStatic
    @JvmOverloads
    fun parse(text: String, maxDepth: Int = DEFAULT_MAX_DEPTH): JsonValue {
        require(maxDepth >= 1) { "maxDepth must be >= 1" }

        var input = text
        // 兼容带 BOM 的文件。
        if (input.isNotEmpty() && input[0] == '\uFEFF') {
            input = input.substring(1)
        }

        val parser = Parser(input, maxDepth)
        val value = parser.parseValue(0)
        parser.skipWhitespace()
        if (!parser.atEnd()) {
            throw parser.fail("unexpected trailing content")
        }
        return value
    }

    private class Parser(private val text: String, private val maxDepth: Int) {
        private var pos: Int = 0

        fun atEnd(): Boolean = pos >= text.length

        fun skipWhitespace() {
            while (pos < text.length) {
                val c = text[pos]
                if (c == ' ' || c == '\t' || c == '\n' || c == '\r') {
                    pos++
                } else {
                    break
                }
            }
        }

        fun fail(message: String): JsonParseException = JsonParseException(message, pos)

        private fun peek(): Char = if (pos < text.length) text[pos] else EOF

        private fun next(): Char {
            if (pos >= text.length) throw fail("unexpected end of input")
            return text[pos++]
        }

        private fun expect(c: Char) {
            if (peek() != c) throw fail("expected '$c' but found '${peek().label()}'")
            pos++
        }

        private fun Char.label(): String = if (this == EOF) "end of input" else "'$this'"

        fun parseValue(depth: Int): JsonValue {
            if (depth > maxDepth) {
                throw fail("maximum nesting depth $maxDepth exceeded")
            }
            skipWhitespace()
            return when (val c = peek()) {
                '{' -> parseObject(depth)
                '[' -> parseArray(depth)
                '"' -> JsonValue.Str(parseString())
                't' -> parseLiteral("true", JsonValue.Bool(true))
                'f' -> parseLiteral("false", JsonValue.Bool(false))
                'n' -> parseLiteral("null", JsonValue.Null)
                else -> {
                    if (c == '-' || c in '0'..'9') parseNumber() else throw fail(
                        "unexpected character ${c.label()}"
                    )
                }
            }
        }

        private fun parseLiteral(word: String, value: JsonValue): JsonValue {
            if (pos + word.length > text.length || text.substring(pos, pos + word.length) != word) {
                throw fail("invalid literal")
            }
            pos += word.length
            return value
        }

        private fun parseObject(depth: Int): JsonValue.Obj {
            expect('{')
            val fields = LinkedHashMap<String, JsonValue>()
            skipWhitespace()
            if (peek() == '}') {
                pos++
                return JsonValue.Obj(fields)
            }
            while (true) {
                skipWhitespace()
                if (peek() != '"') throw fail("expected object key string")
                val key = parseString()
                if (fields.containsKey(key)) {
                    throw fail("duplicate key '$key'")
                }
                skipWhitespace()
                expect(':')
                val value = parseValue(depth + 1)
                fields[key] = value
                skipWhitespace()
                when (peek()) {
                    ',' -> pos++
                    '}' -> {
                        pos++
                        return JsonValue.Obj(fields)
                    }
                    else -> throw fail("expected ',' or '}' in object")
                }
            }
        }

        private fun parseArray(depth: Int): JsonValue.Arr {
            expect('[')
            val items = ArrayList<JsonValue>()
            skipWhitespace()
            if (peek() == ']') {
                pos++
                return JsonValue.Arr(items)
            }
            while (true) {
                items.add(parseValue(depth + 1))
                skipWhitespace()
                when (peek()) {
                    ',' -> pos++
                    ']' -> {
                        pos++
                        return JsonValue.Arr(items)
                    }
                    else -> throw fail("expected ',' or ']' in array")
                }
            }
        }

        private fun parseString(): String {
            expect('"')
            val sb = StringBuilder()
            while (true) {
                val c = next()
                when {
                    c == '"' -> return sb.toString()
                    c == '\\' -> {
                        val esc = next()
                        when (esc) {
                            '"' -> sb.append('"')
                            '\\' -> sb.append('\\')
                            '/' -> sb.append('/')
                            'b' -> sb.append('\b')
                            'f' -> sb.append('\u000C')
                            'n' -> sb.append('\n')
                            'r' -> sb.append('\r')
                            't' -> sb.append('\t')
                            'u' -> {
                                val hex = if (pos + 4 <= text.length) text.substring(pos, pos + 4) else ""
                                if (hex.length != 4 || hex.any { it.lowercaseChar() !in "0123456789abcdef" }) {
                                    throw fail("invalid \\u escape")
                                }
                                pos += 4
                                var code = hex.toInt(16)
                                // 代理对：\uD800-\uDBFF 后必须跟 \uDC00-\uDFFF。
                                if (code in 0xD800..0xDBFF) {
                                    if (pos + 6 > text.length || text[pos] != '\\' || text[pos + 1] != 'u') {
                                        throw fail("unpaired high surrogate in \\u escape")
                                    }
                                    val lowHex = text.substring(pos + 2, pos + 6)
                                    if (lowHex.any { it.lowercaseChar() !in "0123456789abcdef" }) {
                                        throw fail("invalid low surrogate in \\u escape")
                                    }
                                    val low = lowHex.toInt(16)
                                    if (low !in 0xDC00..0xDFFF) {
                                        throw fail("unpaired high surrogate in \\u escape")
                                    }
                                    pos += 6
                                    code = 0x10000 + ((code - 0xD800) shl 10) + (low - 0xDC00)
                                } else if (code in 0xDC00..0xDFFF) {
                                    throw fail("unpaired low surrogate in \\u escape")
                                }
                                sb.append(String(Character.toChars(code)))
                            }
                            else -> throw fail("invalid escape '\\$esc'")
                        }
                    }
                    c < ' ' -> throw fail("unescaped control character in string")
                    else -> sb.append(c)
                }
            }
        }

        private fun parseNumber(): JsonValue.Number {
            val start = pos
            if (peek() == '-') pos++
            if (pos >= text.length || text[pos] !in '0'..'9') throw fail("invalid number")
            if (text[pos] == '0') {
                pos++
                if (pos < text.length && text[pos] in '0'..'9') throw fail("leading zeros are not allowed")
            } else {
                while (pos < text.length && text[pos] in '0'..'9') pos++
            }
            if (peek() == '.') {
                pos++
                if (pos >= text.length || text[pos] !in '0'..'9') throw fail("invalid fraction")
                while (pos < text.length && text[pos] in '0'..'9') pos++
            }
            if (peek() == 'e' || peek() == 'E') {
                pos++
                if (peek() == '+' || peek() == '-') pos++
                if (pos >= text.length || text[pos] !in '0'..'9') throw fail("invalid exponent")
                while (pos < text.length && text[pos] in '0'..'9') pos++
            }
            return JsonValue.Number(text.substring(start, pos))
        }
    }

    // --------------------------------------------------
    // 序列化
    // --------------------------------------------------

    /** 序列化为 JSON 文本。 [pretty] = true 时使用两空格缩进。 */
    fun write(value: JsonValue, pretty: Boolean = true): String {
        val sb = StringBuilder()
        writeValue(sb, value, pretty, 0)
        return sb.toString()
    }

    private fun writeValue(sb: StringBuilder, value: JsonValue, pretty: Boolean, indent: Int) {
        when (value) {
            is JsonValue.Null -> sb.append("null")
            is JsonValue.Bool -> sb.append(if (value.value) "true" else "false")
            is JsonValue.Number -> sb.append(value.raw)
            is JsonValue.Str -> writeString(sb, value.value)
            is JsonValue.Arr -> writeArray(sb, value, pretty, indent)
            is JsonValue.Obj -> writeObject(sb, value, pretty, indent)
        }
    }

    private fun writeArray(sb: StringBuilder, arr: JsonValue.Arr, pretty: Boolean, indent: Int) {
        if (arr.items.isEmpty()) {
            sb.append("[]")
            return
        }
        sb.append('[')
        arr.items.forEachIndexed { index, item ->
            if (index > 0) sb.append(',')
            if (pretty) {
                sb.append('\n')
                sb.append("  ".repeat(indent + 1))
            }
            writeValue(sb, item, pretty, indent + 1)
        }
        if (pretty) {
            sb.append('\n')
            sb.append("  ".repeat(indent))
        }
        sb.append(']')
    }

    private fun writeObject(sb: StringBuilder, obj: JsonValue.Obj, pretty: Boolean, indent: Int) {
        if (obj.fields.isEmpty()) {
            sb.append("{}")
            return
        }
        sb.append('{')
        var index = 0
        for ((key, item) in obj.fields) {
            if (index++ > 0) sb.append(',')
            if (pretty) {
                sb.append('\n')
                sb.append("  ".repeat(indent + 1))
            }
            writeString(sb, key)
            sb.append(':')
            if (pretty) sb.append(' ')
            writeValue(sb, item, pretty, indent + 1)
        }
        if (pretty) {
            sb.append('\n')
            sb.append("  ".repeat(indent))
        }
        sb.append('}')
    }

    private fun writeString(sb: StringBuilder, s: String) {
        sb.append('"')
        for (c in s) {
            when {
                c == '"' -> sb.append("\\\"")
                c == '\\' -> sb.append("\\\\")
                c == '\b' -> sb.append("\\b")
                c == '\u000C' -> sb.append("\\f")
                c == '\n' -> sb.append("\\n")
                c == '\r' -> sb.append("\\r")
                c == '\t' -> sb.append("\\t")
                c < ' ' -> sb.append("\\u").append(String.format("%04x", c.code))
                else -> sb.append(c)
            }
        }
        sb.append('"')
    }
}
