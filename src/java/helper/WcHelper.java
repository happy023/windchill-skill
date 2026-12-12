package ext.wccli;

import java.io.ByteArrayOutputStream;
import java.io.PrintStream;
import java.util.ArrayList;
import java.util.List;

import wt.method.AuthenticationException;
import wt.method.RemoteAccess;
import wt.method.RemoteMethodServer;
import wt.org.WTPrincipal;
import wt.session.SessionHelper;

/**
 * wc-helper: Windchill-side helper for windchill-cli. Deploy sources under
 * &lt;WT_HOME&gt;/src/ext/wccli/, compile with JDK + Windchill classpath into
 * &lt;WT_HOME&gt;/codebase/ext/wccli/.
 * Or run via {@code windchill shell}, which already has the Windchill classpath.
 *
 * <p>Commands are delegated as follows:
 * <ul>
 *   <li>{@code ping / run / call / invoke / describe} -&gt; {@link WcReflect}</li>
 *   <li>{@code type-list / type-show / type-data} -&gt; {@link WcTypeQuery}</li>
 *   <li>{@code type-attr-add} -&gt; {@link WcTypeAttr}</li>
 * </ul>
 * Dispatch, RMS forwarding, and session binding stay in this class.
 *
 * <p>Must remain compatible with <b>JDK 1.7</b> (Windchill MethodServer).
 */
public final class WcHelper implements RemoteAccess {

    static final String HELPER_VERSION = "1.0";
    static final String MARK_OK = "WC_RESULT_OK";
    static final String MARK_ERR = "WC_RESULT_ERR";

    private WcHelper() {}

    public static void main(String[] args) {
        PrintStream out = System.out;
        int code;
        try {
            WcUtil.log("main enter args=" + WcUtil.redactArgs(args)
                    + " ServerFlag=" + RemoteMethodServer.ServerFlag
                    + " thread=" + Thread.currentThread().getName());
            code = dispatch(args, out);
            WcUtil.log("main exit code=" + code);
        } catch (Throwable t) {
            WcUtil.logError("helper unexpected error", t);
            WcUtil.emitErr(out, "helper unexpected error: " + t, t);
            code = 1;
        }
        System.exit(code);
    }

    private static int dispatch(String[] args, PrintStream out) throws Exception {
        List<String> positional = new ArrayList<String>();
        boolean local = false;
        String asUser = null;
        String password = null;
        String argsB64 = null;
        String where = null;
        String limit = null;
        for (int i = 0; i < args.length; i++) {
            String a = args[i];
            if ("--local".equals(a)) {
                local = true;
            } else if ("--as".equals(a)) {
                if (i + 1 >= args.length) {
                    WcUtil.emitErr(out, "--as requires a username", null);
                    return 1;
                }
                asUser = args[++i];
            } else if ("--password".equals(a)) {
                if (i + 1 >= args.length) {
                    WcUtil.emitErr(out, "--password requires a value", null);
                    return 1;
                }
                password = args[++i];
            } else if ("--credentials-b64".equals(a)) {
                if (i + 1 >= args.length) {
                    WcUtil.emitErr(out, "--credentials-b64 requires a value", null);
                    return 1;
                }
                try {
                    Object decoded = WcJson.parse(new String(WcUtil.base64Decode(args[++i]), "UTF-8"));
                    if (decoded instanceof List<?>) {
                        List<?> credentials = (List<?>) decoded;
                        if (credentials.size() == 2 && credentials.get(0) instanceof String
                                && credentials.get(1) instanceof String) {
                            asUser = (String) credentials.get(0);
                            password = (String) credentials.get(1);
                            continue;
                        }
                    }
                } catch (Exception ignored) {
                    // Report malformed input without exposing the encoded credentials.
                }
                WcUtil.emitErr(out, "invalid --credentials-b64", null);
                return 1;
            } else if ("--args-b64".equals(a)) {
                if (i + 1 >= args.length) {
                    WcUtil.emitErr(out, "--args-b64 requires a base64 string", null);
                    return 1;
                }
                argsB64 = args[++i];
            } else if ("--where".equals(a)) {
                if (i + 1 >= args.length) {
                    WcUtil.emitErr(out, "--where requires a clause", null);
                    return 1;
                }
                where = args[++i];
            } else if ("--limit".equals(a)) {
                if (i + 1 >= args.length) {
                    WcUtil.emitErr(out, "--limit requires a number", null);
                    return 1;
                }
                limit = args[++i];
            } else {
                positional.add(a);
            }
        }
        String argsOverride = null;
        if (argsB64 != null) {
            try {
                argsOverride = new String(WcUtil.base64Decode(argsB64), "UTF-8");
            } catch (Exception e) {
                WcUtil.emitErr(out, "--args-b64 decode failed: " + e.getMessage(), e);
                return 1;
            }
        }
        WcUtil.log("dispatch parsed local=" + local
                + " asUser=" + asUser
                + " positional=" + positional
                + " ServerFlag=" + RemoteMethodServer.ServerFlag
                + " session=" + WcUtil.sessionSnapshot());
        if (positional.isEmpty()) {
            WcUtil.emitErr(out, "missing command: ping / run / call / invoke / describe / type-list / type-show / type-data", null);
            return 1;
        }

        if (asUser != null && local) {
            WcUtil.emitErr(out, "--as cannot be used with --local", null);
            return 1;
        }

        if (!local && !RemoteMethodServer.ServerFlag) {
            RemoteMethodServer rms = RemoteMethodServer.getDefault();
            if (asUser != null) {
                if (password == null || password.isEmpty()) {
                    WcUtil.emitErr(out, "--as requires --password", null);
                    return 1;
                }
                rms.setUserName(asUser);
                rms.setPassword(password);
            }
            String[] forward = buildForwardArgs(positional, asUser, argsB64, where, limit);
            return forwardToMethodServer(rms, forward, out);
        }

        if (asUser != null) {
            // Reading the principal can trigger the RMS authentication challenge.
            WTPrincipal principal = SessionHelper.manager.getPrincipal();
            //if (principal == null || !asUser.equals(principal.getName())) {
            //    WcUtil.emitErr(out, "RMS did not authenticate as " + asUser, null);
            //    return 1;
            //}
            WcUtil.log("RMS principal=" + principal.getName());
        }
        String cmd = positional.get(0);
        WcUtil.log("execute cmd=" + cmd + " session=" + WcUtil.sessionSnapshot());
        switch (cmd) {
            case "ping":
                return WcReflect.doPing(out, local, asUser);
            case "run":
                if (positional.size() < 2) {
                    WcUtil.emitErr(out, "usage: run <className> [args...]", null);
                    return 1;
                }
                return WcReflect.doRun(out, positional.get(1),
                        positional.subList(2, positional.size()).toArray(new String[0]));
            case "call":
                if (positional.size() < 2) {
                    WcUtil.emitErr(out, "usage: call <className>.<method> [argsJson]", null);
                    return 1;
                }
                return WcReflect.doCall(out, positional.get(1),
                        argsOverride != null ? argsOverride
                                : (positional.size() > 2 ? positional.get(2) : "[]"));
            case "invoke":
                if (positional.size() < 2) {
                    WcUtil.emitErr(out, "usage: invoke <class>.<fields>.<method> [argsJson]", null);
                    return 1;
                }
                return WcReflect.doInvoke(out, positional.get(1),
                        argsOverride != null ? argsOverride
                                : (positional.size() > 2 ? positional.get(2) : "[]"));
            case "describe":
                if (positional.size() < 2) {
                    WcUtil.emitErr(out, "usage: describe <className>", null);
                    return 1;
                }
                return WcReflect.doDescribe(out, positional.get(1));
            case "type-list":
                return WcTypeQuery.doTypeList(out,
                        positional.size() > 1 ? positional.get(1) : "100");
            case "type-show": {
                String typeName = typeArgFromB64OrPositional(argsOverride, positional, 1);
                if (typeName == null) {
                    WcUtil.emitErr(out, "usage: type-show <className>", null);
                    return 1;
                }
                return WcTypeQuery.doTypeShow(out, typeName);
            }
            case "type-data": {
                String typeName = typeArgFromB64OrPositional(argsOverride, positional, 1);
                if (typeName == null) {
                    WcUtil.emitErr(out,
                            "usage: type-data <className> [--where <clause>] [--limit <n>]",
                            null);
                    return 1;
                }
                return WcTypeQuery.doTypeData(out, typeName,
                        where != null ? where : "",
                        limit != null ? limit : "50");
            }
            case "type-attr-add": {
                // usage: type-attr-add <className> <attrName> <dataType> <displayName>
                //        <isIBA> [<isMultiValue>]
                // Prefer --args-b64 JSON array (avoids Windows CMD treating soft-type '|' as pipe).
                String[] ta = typeAttrAddArgs(argsOverride, positional);
                if (ta == null) {
                    WcUtil.emitErr(out,
                            "usage: type-attr-add <className> <attrName> <dataType> <displayName> <isIBA> [<isMultiValue>]",
                            null);
                    return 1;
                }
                return WcTypeAttr.doTypeAttrAdd(
                        out,
                        ta[0],  // className
                        ta[1],  // attrName
                        ta[2],  // dataType
                        ta[3],  // displayName
                        "true".equals(ta[4]),  // isIBA
                        "true".equals(ta[5]),  // isMultiValue (default single-value)
                        asUser
                );
            }
            default:
                WcUtil.emitErr(out, "unknown command: " + cmd, null);
                return 1;
        }
    }

    /**
     * Read type name from --args-b64 JSON array (preferred on Windows for soft types
     * whose internal name contains '|'), else from positional[index].
     */
    @SuppressWarnings("rawtypes")
    private static String typeArgFromB64OrPositional(
            String argsOverride, List<String> positional, int index
    ) {
        if (argsOverride != null) {
            Object parsed = WcJson.parse(argsOverride);
            if (parsed instanceof List) {
                List list = (List) parsed;
                if (!list.isEmpty() && list.get(0) != null) {
                    return String.valueOf(list.get(0));
                }
            } else if (parsed instanceof String) {
                return (String) parsed;
            }
            return null;
        }
        if (positional.size() > index) {
            return positional.get(index);
        }
        return null;
    }

    /**
     * type-attr-add args: [typeName, attrName, dataType, displayName, isIBA, isMultiValue].
     * From --args-b64 JSON array when present, else positional[1..6].
     * isMultiValue defaults to "false" (single value) when omitted.
     */
    @SuppressWarnings("rawtypes")
    private static String[] typeAttrAddArgs(String argsOverride, List<String> positional) {
        if (argsOverride != null) {
            Object parsed = WcJson.parse(argsOverride);
            if (!(parsed instanceof List)) {
                return null;
            }
            List list = (List) parsed;
            if (list.size() < 5) {
                return null;
            }
            String[] out = new String[6];
            for (int i = 0; i < 5; i++) {
                Object v = list.get(i);
                if (v == null) {
                    return null;
                }
                out[i] = String.valueOf(v);
            }
            out[5] = list.size() >= 6 && list.get(5) != null
                    ? String.valueOf(list.get(5)) : "false";
            return out;
        }
        if (positional.size() < 6) {
            return null;
        }
        String[] out = new String[6];
        out[0] = positional.get(1);
        out[1] = positional.get(2);
        out[2] = positional.get(3);
        out[3] = positional.get(4);
        out[4] = positional.get(5);
        out[5] = positional.size() >= 7 ? positional.get(6) : "false";
        return out;
    }

    private static String[] buildForwardArgs(
            List<String> positional, String asUser, String argsB64,
            String where, String limit) {
        List<String> forward = new ArrayList<String>();
        if (asUser != null) {
            forward.add("--as");
            forward.add(asUser);
        }
        if (argsB64 != null) {
            forward.add("--args-b64");
            forward.add(argsB64);
        }
        forward.addAll(positional);
        if (where != null) {
            forward.add("--where");
            forward.add(where);
        }
        if (limit != null) {
            forward.add("--limit");
            forward.add(limit);
        }
        return forward.toArray(new String[forward.size()]);
    }

    public static String dispatchRemote(String[] args) throws AuthenticationException {
        WcUtil.log("dispatchRemote ENTER ServerFlag=" + RemoteMethodServer.ServerFlag
                + " args=" + WcUtil.redactArgs(args)
                + " thread=" + Thread.currentThread().getName()
                + " session=" + WcUtil.sessionSnapshot());
        ByteArrayOutputStream buf = new ByteArrayOutputStream();
        PrintStream captured;
        try {
            captured = new PrintStream(buf, true, "UTF-8");
        } catch (java.io.UnsupportedEncodingException e) {
            throw new IllegalStateException(e);
        }
        try {
            dispatch(args, captured);
        } catch (AuthenticationException e) {
            throw e;
        } catch (Throwable t) {
            WcUtil.logError("MethodServer dispatch failed", t);
            WcUtil.emitErr(captured, "MethodServer dispatch failed: " + t, t);
        } finally {
            captured.flush();
            captured.close();
        }
        try {
            String protocol = buf.toString("UTF-8");
            String marker = protocol.trim().startsWith(MARK_OK) ? MARK_OK
                    : (protocol.trim().startsWith(MARK_ERR) ? MARK_ERR : "NONE");
            WcUtil.log("dispatchRemote EXIT marker=" + marker
                    + " protocolLen=" + protocol.length()
                    + " session=" + WcUtil.sessionSnapshot());
            return protocol;
        } catch (java.io.UnsupportedEncodingException e) {
            throw new IllegalStateException(e);
        }
    }

    private static int forwardToMethodServer(RemoteMethodServer rms, String[] args, PrintStream out)
            throws Exception {
        WcUtil.log("RMS invoke dispatchRemote begin args=" + WcUtil.redactArgs(args));
        long start = System.currentTimeMillis();
        Object response;
        try {
            response = rms.invoke(
                    "dispatchRemote",
                    WcHelper.class.getName(),
                    null,
                    new Class[] { String[].class },
                    new Object[] { args });
        } catch (Throwable t) {
            WcUtil.logError("RMS invoke dispatchRemote failed after "
                    + (System.currentTimeMillis() - start) + "ms", t);
            throw t;
        }
        String protocol = String.valueOf(response);
        String marker = protocol.trim().startsWith(MARK_OK) ? MARK_OK
                : (protocol.trim().startsWith(MARK_ERR) ? MARK_ERR : "NONE");
        WcUtil.log("RMS invoke dispatchRemote done elapsedMs="
                + (System.currentTimeMillis() - start)
                + " marker=" + marker
                + " protocolLen=" + protocol.length());
        out.print(protocol);
        return protocol.trim().startsWith(MARK_OK) ? 0 : 1;
    }
}
