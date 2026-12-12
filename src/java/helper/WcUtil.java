package ext.wccli;

import java.io.ByteArrayOutputStream;
import java.io.PrintStream;
import java.io.PrintWriter;
import java.io.StringWriter;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.Collection;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

import wt.method.RemoteMethodServer;
import wt.org.WTPrincipal;
import wt.session.SessionHelper;

/**
 * Utility methods extracted from WcHelper: logging, encoding, argument redaction,
 * session snapshot, JSON value conversion, protocol output, and stdout/stderr capture.
 *
 * <p>All methods are public static. JDK 1.7 compatible.
 */
public final class WcUtil {

    private static final String LOG_PREFIX = "[WcUtil]";

    private WcUtil() {}

    // ---- limit parsing ----

    public static int parseLimit(String limitStr, int defaultVal) {
        try {
            int n = Integer.parseInt(limitStr);
            if (n <= 0) return defaultVal;
            if (n > 1000) return 1000;
            return n;
        } catch (NumberFormatException e) {
            return defaultVal;
        }
    }

    // ---- number conversion ----

    public static Long toLong(Object arg) {
        if (arg instanceof Number) return Long.valueOf(((Number) arg).longValue());
        try { return Long.valueOf(String.valueOf(arg).trim()); }
        catch (NumberFormatException e) { throw new IllegalArgumentException("Cannot convert " + arg + " to long"); }
    }

    public static double toDouble(Object arg) {
        if (arg instanceof Number) return ((Number) arg).doubleValue();
        try { return Double.parseDouble(String.valueOf(arg).trim()); }
        catch (NumberFormatException e) { throw new IllegalArgumentException("Cannot convert " + arg + " to double"); }
    }

    // ---- base64 decode (JDK 1.7 compatible, no java.util.Base64) ----

    public static byte[] base64Decode(String s) {
        String alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        ByteArrayOutputStream out = new ByteArrayOutputStream(s.length() * 3 / 4 + 3);
        int buf = 0, bits = 0;
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == '=') break;
            int v = alphabet.indexOf(c);
            if (v < 0) {
                if (Character.isWhitespace(c)) continue;
                throw new IllegalArgumentException("Illegal base64 char: " + c);
            }
            buf = (buf << 6) | v;
            bits += 6;
            if (bits >= 8) { bits -= 8; out.write((buf >> bits) & 0xFF); }
        }
        return out.toByteArray();
    }

    // ---- argument redaction ----

    public static String redactArgs(String[] args) {
        if (args == null) return "null";
        StringBuilder sb = new StringBuilder("[");
        for (int i = 0; i < args.length; i++) {
            if (i > 0) sb.append(", ");
            String option = args[i];
            sb.append(option);
            if (i + 1 < args.length) {
                if ("--password".equals(option) || "--credentials-b64".equals(option)) {
                    sb.append(", <redacted>");
                    i++;
                } else if ("--as".equals(option) || "--args-b64".equals(option)
                        || "--where".equals(option) || "--limit".equals(option)) {
                    sb.append(", ").append(args[++i]);
                }
            }
        }
        sb.append(']');
        return sb.toString();
    }

    // ---- diagnostic logging ----

    public static void log(String message) {
        String line = LOG_PREFIX + " " + message;
        try { System.err.println(line); System.err.flush(); } catch (Throwable ignored) {}
        // LogR returns org.apache.log4j.Logger which is not on helper javac -cp (codebase only).
        if (RemoteMethodServer.ServerFlag) {
            try {
                Class<?> logR = Class.forName("wt.log4j.LogR");
                Object logger = logR.getMethod("getLogger", String.class)
                        .invoke(null, WcUtil.class.getName());
                logger.getClass().getMethod("info", Object.class).invoke(logger, line);
            } catch (Throwable ignored) {}
        }
    }

    public static void logError(String message, Throwable t) {
        String line = LOG_PREFIX + " ERROR " + message + (t == null ? "" : (": " + t));
        try {
            System.err.println(line);
            if (t != null) t.printStackTrace(System.err);
            System.err.flush();
        } catch (Throwable ignored) {}
        if (RemoteMethodServer.ServerFlag) {
            try {
                Class<?> logR = Class.forName("wt.log4j.LogR");
                Object logger = logR.getMethod("getLogger", String.class)
                        .invoke(null, WcUtil.class.getName());
                if (t == null) {
                    logger.getClass().getMethod("error", Object.class).invoke(logger, line);
                } else {
                    logger.getClass().getMethod("error", Object.class, Throwable.class)
                            .invoke(logger, line, t);
                }
            } catch (Throwable ignored) {}
        }
    }

    // ---- session snapshot (safe, no SessionHelper calls) ----

    public static String sessionSnapshot() {
        return "{ServerFlag=" + RemoteMethodServer.ServerFlag
                + ", thread=" + Thread.currentThread().getName() + "}";
    }

    // ---- principal name (best-effort) ----

    public static String currentPrincipalName() {
        try {
            WTPrincipal principal = SessionHelper.manager.getPrincipal();
            if (principal == null) return null;
            return principal.getName();
        } catch (Throwable t) {
            return null;
        }
    }

    // ---- method signature ----

    public static String signature(Method m) {
        StringBuilder sb = new StringBuilder(m.getName()).append('(');
        Class<?>[] types = m.getParameterTypes();
        for (int i = 0; i < types.length; i++) {
            if (i > 0) sb.append(", ");
            sb.append(types[i].getSimpleName());
        }
        return sb.append(')').toString();
    }

    // ---- JSON value conversion ----

    public static Object toJsonValue(Object v) {
        if (v == null || v instanceof String || v instanceof Boolean
                || v instanceof Integer || v instanceof Long
                || v instanceof Short || v instanceof Byte) return v;
        if (v instanceof Double || v instanceof Float) {
            double d = ((Number) v).doubleValue();
            return Double.isNaN(d) || Double.isInfinite(d) ? null : v;
        }
        if (v instanceof Map) {
            Map<String, Object> out = new LinkedHashMap<String, Object>();
            for (Map.Entry<?, ?> e : ((Map<?, ?>) v).entrySet()) {
                out.put(String.valueOf(e.getKey()), toJsonValue(e.getValue()));
            }
            return out;
        }
        if (v instanceof Collection) {
            List<Object> out = new ArrayList<Object>();
            for (Object item : (Collection<?>) v) out.add(toJsonValue(item));
            return out;
        }
        if (v.getClass().isArray()) {
            List<Object> out = new ArrayList<Object>();
            for (int i = 0; i < java.lang.reflect.Array.getLength(v); i++)
                out.add(toJsonValue(java.lang.reflect.Array.get(v, i)));
            return out;
        }
        return String.valueOf(v);
    }

    // ---- argument conversion for reflection ----

    public static Object[] convertArgs(Class<?>[] types, List<Object> args) {
        Object[] out = new Object[types.length];
        for (int i = 0; i < types.length; i++) out[i] = convert(args.get(i), types[i]);
        return out;
    }

    public static Object convert(Object arg, Class<?> type) {
        if (arg == null) {
            if (type.isPrimitive()) throw new IllegalArgumentException("null cannot be assigned to primitive " + type.getName());
            return null;
        }
        if (type.isInstance(arg)) return arg;
        if (type == String.class) return String.valueOf(arg);
        if (type == int.class || type == Integer.class) return Integer.valueOf(toLong(arg).intValue());
        if (type == long.class || type == Long.class) return Long.valueOf(toLong(arg).longValue());
        if (type == double.class || type == Double.class) return Double.valueOf(toDouble(arg));
        if (type == float.class || type == Float.class) return Float.valueOf((float) toDouble(arg));
        if (type == short.class || type == Short.class) return Short.valueOf(toLong(arg).shortValue());
        if (type == byte.class || type == Byte.class) return Byte.valueOf(toLong(arg).byteValue());
        if (type == boolean.class || type == Boolean.class) {
            if (arg instanceof Boolean) return arg;
            throw new IllegalArgumentException("Cannot convert " + arg + " to boolean");
        }
        if (type == char.class || type == Character.class) {
            String s = String.valueOf(arg);
            if (s.length() == 1) return Character.valueOf(s.charAt(0));
            throw new IllegalArgumentException("Cannot convert " + arg + " to char");
        }
        if (type.isArray() && arg instanceof List) {
            List<?> list = (List<?>) arg;
            Class<?> comp = type.getComponentType();
            Object array = java.lang.reflect.Array.newInstance(comp, list.size());
            for (int i = 0; i < list.size(); i++)
                java.lang.reflect.Array.set(array, i, convert(list.get(i), comp));
            return array;
        }
        if (Collection.class.isAssignableFrom(type) && arg instanceof List) return arg;
        if (Map.class.isAssignableFrom(type) && arg instanceof Map) return arg;
        throw new IllegalArgumentException("Unsupported type conversion: " + type.getName() + " from " + arg);
    }

    // ---- protocol output ----

    public static void emitOk(PrintStream out, Object payload) {
        out.println(WcHelper.MARK_OK);
        out.println(WcJson.write(payload));
    }

    public static void emitErr(PrintStream out, String message, Throwable t) {
        out.println(WcHelper.MARK_ERR);
        Map<String, Object> payload = new LinkedHashMap<String, Object>();
        payload.put("error", message);
        if (t != null) {
            StringWriter sw = new StringWriter();
            t.printStackTrace(new PrintWriter(sw));
            payload.put("trace", sw.toString());
        }
        out.println(WcJson.write(payload));
    }

    // ---- stdout/stderr capture ----

    public static final class Capture {
        private final PrintStream origOut = System.out;
        private final PrintStream origErr = System.err;
        private final ByteArrayOutputStream buf = new ByteArrayOutputStream();

        public Capture() {
            PrintStream cap;
            try { cap = new PrintStream(buf, true, "UTF-8"); }
            catch (java.io.UnsupportedEncodingException e) { throw new IllegalStateException(e); }
            System.setOut(cap);
            System.setErr(cap);
        }

        public void restore() { System.setOut(origOut); System.setErr(origErr); }

        public String text() {
            try { return buf.toString("UTF-8"); }
            catch (java.io.UnsupportedEncodingException e) { throw new IllegalStateException(e); }
        }
    }
}
