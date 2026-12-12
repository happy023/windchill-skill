package ext.wccli;

import java.io.PrintStream;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

import wt.method.RemoteMethodServer;

/**
 * Reflection subcommands: ping/run/call/invoke/describe.
 * Extracted from WcHelper. Uses WcUtil for protocol and logging. JDK 1.7 compatible.
 */
public final class WcReflect {

    private WcReflect() {}

    // ---- ping ----

    public static int doPing(PrintStream out, boolean local, String asUser) {
        boolean rms = !local && RemoteMethodServer.ServerFlag;
        Map<String, Object> payload = new LinkedHashMap<String, Object>();
        payload.put("helper_version", WcHelper.HELPER_VERSION);
        payload.put("java_version", System.getProperty("java.version"));
        payload.put("os", System.getProperty("os.name"));
        payload.put("remote_method_server", rms);
        payload.put("mode", rms ? "rms" : "local");
        if (asUser != null) payload.put("as", asUser);
        WcUtil.emitOk(out, payload);
        return 0;
    }

    // ---- run ----

    public static int doRun(PrintStream out, String className, String[] mainArgs) {
        Method main;
        try {
            Class<?> cls = Class.forName(className);
            main = cls.getMethod("main", String[].class);
        } catch (Throwable t) {
            WcUtil.emitErr(out, "Class or main method not found: " + className, t);
            return 1;
        }
        WcUtil.Capture cap = new WcUtil.Capture();
        try {
            main.invoke(null, (Object) mainArgs);
        } catch (InvocationTargetException e) {
            cap.restore();
            WcUtil.emitErr(out, className + ".main threw: " + e.getCause(), e.getCause());
            return 1;
        } catch (Throwable t) {
            cap.restore();
            WcUtil.emitErr(out, "main execution failed: " + t, t);
            return 1;
        }
        cap.restore();
        Map<String, Object> payload = new LinkedHashMap<String, Object>();
        payload.put("class", className);
        payload.put("output", cap.text());
        WcUtil.emitOk(out, payload);
        return 0;
    }

    // ---- call ----

    public static int doCall(PrintStream out, String target, String argsJson) {
        WcUtil.log("doCall begin target=" + target + " argsJson=" + argsJson
                + " session=" + WcUtil.sessionSnapshot());
        int dot = target.lastIndexOf('.');
        if (dot <= 0 || dot == target.length() - 1) {
            WcUtil.emitErr(out, "Target format: <FQCN>.<staticMethod>: " + target, null);
            return 1;
        }
        String className = target.substring(0, dot);
        String methodName = target.substring(dot + 1);
        List<Object> callArgs;
        Class<?> cls;
        try {
            cls = Class.forName(className);
            Object parsed = WcJson.parse(argsJson);
            if (!(parsed instanceof List))
                throw new IllegalArgumentException("argsJson must be a JSON array: " + argsJson);
            @SuppressWarnings("unchecked")
            List<Object> list = (List<Object>) parsed;
            callArgs = list;
        } catch (Throwable t) {
            WcUtil.logError("doCall parse failed target=" + target, t);
            WcUtil.emitErr(out, "Parse target or args failed: " + t.getMessage(), t);
            return 1;
        }
        Method method = null;
        Object[] converted = null;
        StringBuilder mismatch = new StringBuilder();
        for (Method m : cls.getMethods()) {
            if (!m.getName().equals(methodName) || !Modifier.isStatic(m.getModifiers())) continue;
            mismatch.append("\n  ").append(WcUtil.signature(m));
            if (m.getParameterTypes().length != callArgs.size()) continue;
            try {
                converted = WcUtil.convertArgs(m.getParameterTypes(), callArgs);
                method = m;
                break;
            } catch (IllegalArgumentException e) {
                mismatch.append(" -> ").append(e.getMessage());
            }
        }
        if (method == null) {
            WcUtil.emitErr(out, "No matching " + target + " with " + callArgs.size()
                    + " params" + mismatch, null);
            return 1;
        }
        WcUtil.log("doCall invoke " + WcUtil.signature(method) + " session=" + WcUtil.sessionSnapshot());
        Object result;
        try {
            result = method.invoke(null, converted);
        } catch (InvocationTargetException e) {
            WcUtil.logError("doCall threw " + target, e.getCause());
            WcUtil.emitErr(out, target + " threw: " + e.getCause(), e.getCause());
            return 1;
        } catch (Throwable t) {
            WcUtil.logError("doCall failed " + target, t);
            WcUtil.emitErr(out, "Call " + target + " failed: " + t, t);
            return 1;
        }
        WcUtil.log("doCall ok target=" + target + " session=" + WcUtil.sessionSnapshot());
        Map<String, Object> payload = new LinkedHashMap<String, Object>();
        payload.put("target", target);
        payload.put("result", WcUtil.toJsonValue(result));
        WcUtil.emitOk(out, payload);
        return 0;
    }

    // ---- invoke ----

    public static int doInvoke(PrintStream out, String target, String argsJson) {
        ParsedInvoke parsed;
        try {
            parsed = parseInvokeTarget(target);
        } catch (Exception e) {
            WcUtil.emitErr(out, "Parse invoke target failed: " + e.getMessage(), e);
            return 1;
        }
        List<Object> callArgs;
        try {
            Object raw = WcJson.parse(argsJson);
            if (!(raw instanceof List))
                throw new IllegalArgumentException("argsJson must be a JSON array: " + argsJson);
            @SuppressWarnings("unchecked")
            List<Object> list = (List<Object>) raw;
            callArgs = list;
        } catch (Throwable t) {
            WcUtil.emitErr(out, "Parse args failed: " + t.getMessage(), t);
            return 1;
        }
        Object receiver;
        Class<?> receiverType;
        try {
            receiver = resolveFieldChain(parsed.cls, parsed.fields);
            if (receiver != null) receiverType = receiver.getClass();
            else if (!parsed.fields.isEmpty()) receiverType = fieldTypeAfterChain(parsed.cls, parsed.fields);
            else receiverType = parsed.cls;
        } catch (Throwable t) {
            WcUtil.emitErr(out, "Resolve field chain failed: " + t.getMessage(), t);
            return 1;
        }
        Method method = null;
        Object[] converted = null;
        StringBuilder mismatch = new StringBuilder();
        for (Method m : receiverType.getMethods()) {
            if (!m.getName().equals(parsed.methodName)) continue;
            if (receiver == null && !Modifier.isStatic(m.getModifiers())) continue;
            mismatch.append("\n  ").append(WcUtil.signature(m));
            if (m.getParameterTypes().length != callArgs.size()) continue;
            try {
                converted = WcUtil.convertArgs(m.getParameterTypes(), callArgs);
                method = m;
                break;
            } catch (IllegalArgumentException e) {
                mismatch.append(" -> ").append(e.getMessage());
            }
        }
        if (method == null) {
            WcUtil.emitErr(out, "No matching " + target + " with " + callArgs.size()
                    + " params" + mismatch, null);
            return 1;
        }
        Object result;
        try {
            result = method.invoke(receiver, converted);
        } catch (InvocationTargetException e) {
            WcUtil.emitErr(out, target + " threw: " + e.getCause(), e.getCause());
            return 1;
        } catch (Throwable t) {
            WcUtil.emitErr(out, "Invoke " + target + " failed: " + t, t);
            return 1;
        }
        Map<String, Object> payload = new LinkedHashMap<String, Object>();
        payload.put("target", target);
        payload.put("result", WcUtil.toJsonValue(result));
        WcUtil.emitOk(out, payload);
        return 0;
    }

    // ---- describe ----

    public static int doDescribe(PrintStream out, String className) {
        Class<?> cls;
        try {
            cls = Class.forName(className);
        } catch (Throwable t) {
            WcUtil.emitErr(out, "Class not found: " + className, t);
            return 1;
        }
        List<Object> methods = new ArrayList<Object>();
        for (Method m : cls.getMethods()) {
            if (m.getDeclaringClass() == Object.class) continue;
            Map<String, Object> entry = new LinkedHashMap<String, Object>();
            entry.put("name", m.getName());
            entry.put("static", Boolean.valueOf(Modifier.isStatic(m.getModifiers())));
            entry.put("return", m.getReturnType().getName());
            List<Object> params = new ArrayList<Object>();
            for (Class<?> t : m.getParameterTypes()) params.add(t.getName());
            entry.put("params", params);
            entry.put("signature", WcUtil.signature(m));
            methods.add(entry);
        }
        List<Object> fields = new ArrayList<Object>();
        for (Field f : cls.getFields()) {
            Map<String, Object> entry = new LinkedHashMap<String, Object>();
            entry.put("name", f.getName());
            entry.put("static", Boolean.valueOf(Modifier.isStatic(f.getModifiers())));
            entry.put("type", f.getType().getName());
            fields.add(entry);
        }
        Map<String, Object> payload = new LinkedHashMap<String, Object>();
        payload.put("class", className);
        payload.put("methods", methods);
        payload.put("fields", fields);
        WcUtil.emitOk(out, payload);
        return 0;
    }

    // ---- invoke helpers ----

    static final class ParsedInvoke {
        final Class<?> cls;
        final List<String> fields;
        final String methodName;
        ParsedInvoke(Class<?> cls, List<String> fields, String methodName) {
            this.cls = cls; this.fields = fields; this.methodName = methodName;
        }
    }

    private static ParsedInvoke parseInvokeTarget(String target) throws ClassNotFoundException {
        String[] parts = target.split("\\.");
        if (parts.length < 3)
            throw new IllegalArgumentException("Target format: <Class>.<field>.<method>: " + target);
        ClassNotFoundException last = null;
        for (int classEnd = parts.length - 2; classEnd >= 1; classEnd--) {
            String className = joinDots(parts, 0, classEnd);
            try {
                Class<?> cls = Class.forName(className);
                List<String> fields = new ArrayList<String>();
                for (int i = classEnd; i < parts.length - 1; i++) fields.add(parts[i]);
                return new ParsedInvoke(cls, fields, parts[parts.length - 1]);
            } catch (ClassNotFoundException e) { last = e; }
        }
        throw last != null ? last : new ClassNotFoundException(target);
    }

    private static String joinDots(String[] parts, int from, int toExclusive) {
        StringBuilder sb = new StringBuilder(parts[from]);
        for (int i = from + 1; i < toExclusive; i++) sb.append('.').append(parts[i]);
        return sb.toString();
    }

    private static Object resolveFieldChain(Class<?> cls, List<String> fields) throws Exception {
        Object current = null;
        Class<?> type = cls;
        for (int i = 0; i < fields.size(); i++) {
            Field f = type.getField(fields.get(i));
            current = f.get(current);
            if (current == null && i < fields.size() - 1)
                throw new IllegalStateException("Field " + fields.get(i) + " is null, chain broken");
            type = current != null ? current.getClass() : f.getType();
        }
        return current;
    }

    private static Class<?> fieldTypeAfterChain(Class<?> cls, List<String> fields) throws Exception {
        Class<?> type = cls;
        for (String name : fields) type = type.getField(name).getType();
        return type;
    }
}
