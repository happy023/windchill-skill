package ext.wccli;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * WcJson - windchill-cli helper minimal JSON writer + recursive-descent parser.
 * Supports String/Number/Boolean/null/Array/Object. Numbers parsed as Long or Double.
 * Objects use LinkedHashMap for insertion order.
 *
 * <p>JDK 1.7 compatible.
 */
public final class WcJson {

    private WcJson() {}

    public static String write(Object v) {
        StringBuilder sb = new StringBuilder();
        writeValue(v, sb);
        return sb.toString();
    }

    private static void writeValue(Object v, StringBuilder sb) {
        if (v == null) {
            sb.append("null");
        } else if (v instanceof String) {
            writeString((String) v, sb);
        } else if ((v instanceof Double && !Double.isFinite((Double) v))
                || (v instanceof Float && !Float.isFinite((Float) v))) {
            throw new IllegalArgumentException("JSON cannot represent non-finite numbers");
        } else if (v instanceof Number || v instanceof Boolean) {
            sb.append(v);
        } else if (v instanceof Map) {
            sb.append('{');
            boolean first = true;
            for (Map.Entry<?, ?> e : ((Map<?, ?>) v).entrySet()) {
                if (!first) { sb.append(','); }
                first = false;
                writeString(String.valueOf(e.getKey()), sb);
                sb.append(':');
                writeValue(e.getValue(), sb);
            }
            sb.append('}');
        } else if (v instanceof Iterable) {
            sb.append('[');
            boolean first = true;
            for (Object item : (Iterable<?>) v) {
                if (!first) { sb.append(','); }
                first = false;
                writeValue(item, sb);
            }
            sb.append(']');
        } else {
            writeString(String.valueOf(v), sb);
        }
    }

    private static void writeString(String s, StringBuilder sb) {
        sb.append('"');
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            switch (c) {
                case '"': sb.append("\\\""); break;
                case '\\': sb.append("\\\\"); break;
                case '\n': sb.append("\\n"); break;
                case '\r': sb.append("\\r"); break;
                case '\t': sb.append("\\t"); break;
                case '\b': sb.append("\\b"); break;
                case '\f': sb.append("\\f"); break;
                default:
                    if (c < 0x20) {
                        sb.append(String.format("\\u%04x", (int) c));
                    } else {
                        sb.append(c);
                    }
            }
        }
        sb.append('"');
    }

    public static Object parse(String text) {
        return new Parser(text).parse();
    }

    private static final class Parser {
        private final String s;
        private int pos;

        Parser(String s) { this.s = s; }

        Object parse() {
            Object v = parseValue();
            skipWs();
            if (pos != s.length()) {
                throw error("JSON extra content at end");
            }
            return v;
        }

        private Object parseValue() {
            skipWs();
            if (pos >= s.length()) {
                throw error("Unexpected JSON end");
            }
            char c = s.charAt(pos);
            switch (c) {
                case '{': return parseObject();
                case '[': return parseArray();
                case '"': return parseString();
                case 't': expect("true"); return Boolean.TRUE;
                case 'f': expect("false"); return Boolean.FALSE;
                case 'n': expect("null"); return null;
                default: return parseNumber();
            }
        }

        private Map<String, Object> parseObject() {
            Map<String, Object> map = new LinkedHashMap<String, Object>();
            pos++;
            skipWs();
            if (peek('}')) { pos++; return map; }
            while (true) {
                skipWs();
                String key = parseString();
                skipWs();
                expect(':');
                map.put(key, parseValue());
                skipWs();
                if (peek(',')) { pos++; }
                else { expect('}'); return map; }
            }
        }

        private List<Object> parseArray() {
            List<Object> list = new ArrayList<Object>();
            pos++;
            skipWs();
            if (peek(']')) { pos++; return list; }
            while (true) {
                list.add(parseValue());
                skipWs();
                if (peek(',')) { pos++; }
                else { expect(']'); return list; }
            }
        }

        private String parseString() {
            expect('"');
            StringBuilder sb = new StringBuilder();
            while (pos < s.length()) {
                char c = s.charAt(pos++);
                if (c == '"') return sb.toString();
                if (c == '\\') {
                    if (pos >= s.length()) break;
                    char esc = s.charAt(pos++);
                    switch (esc) {
                        case '"': sb.append('"'); break;
                        case '\\': sb.append('\\'); break;
                        case '/': sb.append('/'); break;
                        case 'n': sb.append('\n'); break;
                        case 'r': sb.append('\r'); break;
                        case 't': sb.append('\t'); break;
                        case 'b': sb.append('\b'); break;
                        case 'f': sb.append('\f'); break;
                        case 'u':
                            if (pos + 4 > s.length()) throw error("\\u escape incomplete");
                            int code = 0;
                            for (int i = 0; i < 4; i++) {
                                char hex = s.charAt(pos++);
                                int digit = Character.digit(hex, 16);
                                if (hex > 127 || digit < 0) throw error("Invalid Unicode escape");
                                code = code * 16 + digit;
                            }
                            sb.append((char) code);
                            break;
                        default: throw error("Invalid escape at " + (pos - 1));
                    }
                } else {
                    if (c < 0x20) throw error("Unescaped control character");
                    sb.append(c);
                }
            }
            throw error("Unclosed string");
        }

        private void digits() {
            int start = pos;
            while (pos < s.length() && s.charAt(pos) >= '0' && s.charAt(pos) <= '9') pos++;
            if (pos == start) throw error("Expected digit at " + pos);
        }

        private Object parseNumber() {
            int start = pos;
            if (peek('-')) pos++;
            if (peek('0')) pos++;
            else digits();
            boolean floating = false;
            if (peek('.')) {
                floating = true;
                pos++;
                digits();
            }
            if (peek('e') || peek('E')) {
                floating = true;
                pos++;
                if (peek('-') || peek('+')) pos++;
                digits();
            }
            String num = s.substring(start, pos);
            try {
                if (!floating) return Long.valueOf(num);
                double value = Double.parseDouble(num);
                if (!Double.isFinite(value)) throw error("Number out of range");
                return value;
            } catch (NumberFormatException e) {
                throw error("Invalid number: " + num);
            }
        }

        private void skipWs() {
            while (pos < s.length()) {
                char c = s.charAt(pos);
                if (c == ' ' || c == '\t' || c == '\n' || c == '\r') pos++;
                else break;
            }
        }

        private boolean peek(char c) {
            return pos < s.length() && s.charAt(pos) == c;
        }

        private void expect(char c) {
            if (!peek(c)) throw error("Expected '" + c + "' at " + pos);
            pos++;
        }

        private void expect(String word) {
            if (!s.startsWith(word, pos)) throw error("Expected " + word + " at " + pos);
            pos += word.length();
        }

        private IllegalArgumentException error(String msg) {
            return new IllegalArgumentException("JSON parse failed: " + msg);
        }
    }
}
