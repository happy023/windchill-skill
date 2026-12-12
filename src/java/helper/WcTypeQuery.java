package ext.wccli;

import java.io.File;
import java.io.FileInputStream;
import java.io.InputStream;
import java.io.PrintStream;
import java.lang.reflect.Constructor;
import java.lang.reflect.Method;
import java.sql.Connection;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Properties;
import java.util.Set;

import wt.introspection.BaseTableInfo;
import wt.introspection.ClassInfo;
import wt.introspection.ColumnDescriptor;
import wt.introspection.DatabaseInfo;
import wt.introspection.WTIntrospector;
import wt.method.MethodContext;
import wt.pom.WTConnection;

/**
 * Windchill modeled type query helpers (type-list / type-show / type-data).
 * Uses direct Windchill introspection APIs. JDK 1.7 compatible.
 *
 * <p>Optional classes that may be absent on older Windchill (MappedRegistry,
 * ModeledObjectTableColumnDescriptors) are loaded via thin Class.forName.
 */
public final class WcTypeQuery {

    private WcTypeQuery() {}

    // ---- type-list ----

    public static int doTypeList(PrintStream out, String limitStr) {
        int limit = WcUtil.parseLimit(limitStr, 100);
        List<Map<String, Object>> models = new ArrayList<Map<String, Object>>();
        try {
            listFromRegistryFile(models, limit);
        } catch (Throwable t) {
            WcUtil.emitErr(out, "Failed to get model list: " + t.getMessage(), t);
            return 1;
        }
        Map<String, Object> payload = new LinkedHashMap<String, Object>();
        payload.put("models", models);
        payload.put("count", Integer.valueOf(models.size()));
        WcUtil.emitOk(out, payload);
        return 0;
    }

    private static void listFromRegistryFile(List<Map<String, Object>> models, int limit)
            throws Exception {
        if (tryMappedRegistry(models, limit)) return;
        tryFromPropertiesFile(models, limit);
    }

    /**
     * Optional: MappedRegistry exists on some newer Windchill builds (not WC 10.2).
     * Keep Class.forName so older servers still compile and run.
     */
    private static boolean tryMappedRegistry(List<Map<String, Object>> models, int limit) {
        try {
            Class<?> mappedRegClass = Class.forName("wt.util.jmx.MappedRegistry");
            String binDir = System.getProperty("wt.generation.bin.dir");
            if (binDir == null || binDir.length() == 0) {
                WcUtil.log("type-list: wt.generation.bin.dir not set, skip MappedRegistry");
                return false;
            }
            Method getMethod = mappedRegClass.getMethod("get", String.class, String.class);
            Object registry = getMethod.invoke(null, "modelRegistry.properties", binDir);
            if (!(registry instanceof Map)) {
                if (registry != null) {
                    WcUtil.log("type-list: MappedRegistry returned non-Map: "
                            + registry.getClass().getName());
                }
                return false;
            }
            Map<?, ?> regMap = (Map<?, ?>) registry;
            int count = 0;
            Set<String> seen = new HashSet<String>();
            for (Object entryObj : regMap.entrySet()) {
                if (count >= limit) break;
                Map.Entry<?, ?> entry = (Map.Entry<?, ?>) entryObj;
                Object rawValue = entry.getValue();
                if (rawValue == null) continue;
                String className = rawValue instanceof String
                        ? (String) rawValue : String.valueOf(rawValue);
                if (className.length() == 0 || seen.contains(className)) continue;
                seen.add(className);
                try {
                    Map<String, Object> info = classInfoToModel(className);
                    if (info != null) {
                        models.add(info);
                        count++;
                    }
                } catch (Throwable ignored) {}
            }
            if (count > 0) return true;
            WcUtil.log("type-list: MappedRegistry returned " + regMap.size()
                    + " entries but no valid models");
            return false;
        } catch (ClassNotFoundException e) {
            WcUtil.log("type-list: MappedRegistry class not found, fallback to file read");
            return false;
        } catch (Throwable t) {
            WcUtil.log("type-list: MappedRegistry failed: " + t.getMessage());
            return false;
        }
    }

    /** Fallback: read modelRegistry.properties. Format: pkg=SimpleName -> FQCN=pkg.SimpleName */
    private static void tryFromPropertiesFile(List<Map<String, Object>> models, int limit)
            throws Exception {
        String wtHome = System.getenv("WT_HOME");
        if (wtHome == null || wtHome.length() == 0)
            throw new Exception("WT_HOME env not set");
        Properties props = new Properties();
        InputStream is = null;
        String[] cpPaths = {"modelRegistry.properties", "wt/model/modelRegistry.properties"};
        for (int i = 0; i < cpPaths.length; i++) {
            is = WcTypeQuery.class.getClassLoader().getResourceAsStream(cpPaths[i]);
            if (is != null) break;
        }
        if (is == null) {
            File f = new File(wtHome, "codebase/modelRegistry.properties");
            if (!f.isFile()) f = new File(wtHome, "codebase/wt/model/modelRegistry.properties");
            if (!f.isFile()) throw new Exception("modelRegistry.properties not found");
            is = new FileInputStream(f);
        }
        try {
            props.load(is);
        } finally {
            is.close();
        }

        int count = 0;
        Set<String> seen = new HashSet<String>();
        for (Object keyObj : props.keySet()) {
            if (count >= limit) break;
            String pkg = String.valueOf(keyObj).trim();
            String simpleName = String.valueOf(props.get(keyObj)).trim();
            if (pkg.length() == 0 || simpleName.length() == 0 || pkg.startsWith("#")) continue;
            String className = pkg + "." + simpleName;
            if (seen.contains(className)) continue;
            seen.add(className);
            try {
                Map<String, Object> info = classInfoToModel(className);
                if (info != null) {
                    models.add(info);
                    count++;
                }
            } catch (Throwable ignored) {}
        }

        String[] nativeTypes = {
                "wt.part.WTPart", "wt.doc.WTDocument", "wt.epm.EPMDocument",
                "wt.change2.WTChangeOrder2", "wt.change2.WTChangeRequest2",
                "wt.change2.WTChangeActivity2", "wt.maturity.PromotionNotice",
        };
        for (int i = 0; i < nativeTypes.length; i++) {
            if (count >= limit) break;
            String nt = nativeTypes[i];
            if (seen.contains(nt)) continue;
            try {
                Map<String, Object> info = classInfoToModel(nt);
                if (info != null) {
                    models.add(info);
                    count++;
                    seen.add(nt);
                }
            } catch (Throwable ignored) {}
        }
    }

    // ---- ClassInfo helpers ----

    public static ClassInfo getClassInfoCompat(String className) throws Exception {
        return WTIntrospector.getClassInfo(className);
    }

    public static Map<String, Object> classInfoToModel(String className) {
        try {
            ClassInfo classInfo = getClassInfoCompat(className);
            if (classInfo == null) return null;
            DatabaseInfo dbInfo = classInfo.getDatabaseInfo();
            BaseTableInfo baseTable = dbInfo.getBaseTableInfo();
            String tableName = baseTable.getTablename();
            if ("N/A".equals(tableName) || tableName == null || tableName.length() == 0) {
                return null;
            }
            Map<String, Object> model = new LinkedHashMap<String, Object>();
            model.put("className", className);
            model.put("tableName", tableName);
            int lastDot = className.lastIndexOf('.');
            model.put("simpleName",
                    lastDot >= 0 ? className.substring(lastDot + 1) : className);
            return model;
        } catch (Throwable t) {
            return null;
        }
    }

    // ---- type-show ----

    public static int doTypeShow(PrintStream out, String className) {
        Map<String, Object> payload;
        try {
            payload = buildTypeDetail(className);
        } catch (Throwable t) {
            WcUtil.emitErr(out,
                    "Failed to get model detail: " + className + " - " + t.getMessage(), t);
            return 1;
        }
        WcUtil.emitOk(out, payload);
        return 0;
    }

    private static Map<String, Object> buildTypeDetail(String className) throws Exception {
        ClassInfo classInfo = getClassInfoCompat(className);
        if (classInfo == null) {
            throw new Exception("WTIntrospector.getClassInfo returned null: " + className);
        }
        Map<String, Object> payload = new LinkedHashMap<String, Object>();
        payload.put("className", className);
        DatabaseInfo dbInfo = classInfo.getDatabaseInfo();
        BaseTableInfo baseTable = dbInfo.getBaseTableInfo();
        payload.put("tableName", baseTable.getTablename());
        try {
            ClassInfo parentClassInfo = classInfo.getParentClassInfo();
            if (parentClassInfo != null) {
                payload.put("parentClass", parentClassInfo.getClassname());
            }
        } catch (Throwable ignored) {}

        List<Map<String, Object>> attributes = new ArrayList<Map<String, Object>>();
        ColumnDescriptor[] columnDescs = baseTable.getColumnDescriptors();
        if (columnDescs != null) {
            for (int i = 0; i < columnDescs.length; i++) {
                try {
                    Map<String, Object> attr = buildAttributeDetail(classInfo, columnDescs[i]);
                    if (attr != null) attributes.add(attr);
                } catch (Throwable ignored) {}
            }
        }
        payload.put("attributes", attributes);
        payload.put("attributeCount", Integer.valueOf(attributes.size()));
        return payload;
    }

    private static Map<String, Object> buildAttributeDetail(
            ClassInfo classInfo, ColumnDescriptor colDesc
    ) {
        Map<String, Object> attr = new LinkedHashMap<String, Object>();
        String columnName = colDesc.getName();
        attr.put("columnName", columnName);

        // Optional richer descriptors on some Windchill versions (absent on 10.2).
        if (tryModeledColumnDescriptor(attr, classInfo, columnName)) {
            return attr;
        }

        attr.put("name", columnName);
        attr.put("javaType", colDesc.getJavaType());
        attr.put("sqlType", String.valueOf(colDesc.getSQLType()));
        attr.put("required", String.valueOf(colDesc.isRequired()));
        attr.put("length", String.valueOf(colDesc.getLength()));
        attr.put("indexed", Boolean.valueOf(colDesc.isIndexed()));
        attr.put("unique", Boolean.valueOf(colDesc.isUnique()));
        return attr;
    }

    private static boolean tryModeledColumnDescriptor(
            Map<String, Object> attr, ClassInfo classInfo, String columnName
    ) {
        try {
            Class<?> descClass = Class.forName(
                    "com.ptc.tools.modeled.ModeledObjectTableColumnDescriptors");
            Constructor<?> ctor = descClass.getConstructor(ClassInfo.class, String.class);
            Object desc = ctor.newInstance(classInfo, columnName);
            attr.put("name", String.valueOf(
                    desc.getClass().getMethod("getColdescName").invoke(desc)));
            attr.put("javaType", String.valueOf(
                    desc.getClass().getMethod("getJavaType").invoke(desc)));
            attr.put("sqlType", String.valueOf(
                    desc.getClass().getMethod("getSqlType").invoke(desc)));
            try {
                attr.put("required", String.valueOf(
                        desc.getClass().getMethod("getIsrequired").invoke(desc)));
            } catch (Throwable ignored) {}
            try {
                attr.put("length", String.valueOf(
                        desc.getClass().getMethod("getIslength").invoke(desc)));
            } catch (Throwable ignored) {}
            try {
                attr.put("indexed", desc.getClass().getMethod("getIndexed").invoke(desc));
            } catch (Throwable ignored) {}
            try {
                attr.put("unique", desc.getClass().getMethod("getUnique").invoke(desc));
            } catch (Throwable ignored) {}
            return true;
        } catch (Throwable t) {
            return false;
        }
    }

    // ---- type-data ----

    public static int doTypeData(
            PrintStream out, String className, String whereClause, String limitStr
    ) {
        int limit = WcUtil.parseLimit(limitStr, 50);
        if (limit > 500) limit = 500;
        try {
            List<Map<String, Object>> rows = queryTypeData(className, whereClause, limit);
            Map<String, Object> payload = new LinkedHashMap<String, Object>();
            payload.put("className", className);
            payload.put("rows", rows);
            payload.put("rowCount", Integer.valueOf(rows.size()));
            payload.put("limit", Integer.valueOf(limit));
            WcUtil.emitOk(out, payload);
            return 0;
        } catch (Throwable t) {
            WcUtil.emitErr(out,
                    "Failed to query model data: " + className + " - " + t.getMessage(), t);
            return 1;
        }
    }

    private static List<Map<String, Object>> queryTypeData(
            String className, String whereClause, int limit
    ) throws Exception {
        ClassInfo classInfo = getClassInfoCompat(className);
        if (classInfo == null) throw new Exception("getClassInfoCompat returned null");
        DatabaseInfo dbInfo = classInfo.getDatabaseInfo();
        BaseTableInfo baseTable = dbInfo.getBaseTableInfo();
        String tableName = baseTable.getTablename();
        if ("N/A".equals(tableName)) throw new Exception("No DB table for: " + className);

        String whereTrimmed = (whereClause != null) ? whereClause.trim() : "";
        if (whereTrimmed.length() > 0) {
            whereTrimmed = validateWhereClause(whereTrimmed);
        }

        MethodContext methodContext = MethodContext.getContext();
        Object wtConnObj = methodContext.getConnection();
        Connection conn;
        if (wtConnObj instanceof WTConnection) {
            conn = ((WTConnection) wtConnObj).getConnection();
        } else {
            conn = (Connection) wtConnObj;
        }

        String sql = "SELECT * FROM " + tableName;
        if (whereTrimmed.length() > 0) {
            sql += " WHERE " + whereTrimmed;
        }
        int dbMajorVersion = 0;
        try {
            dbMajorVersion = conn.getMetaData().getDatabaseMajorVersion();
        } catch (Throwable ignored) {}
        if (dbMajorVersion >= 12) {
            sql += " FETCH FIRST " + limit + " ROWS ONLY";
        } else if (whereTrimmed.length() > 0) {
            sql += " AND ROWNUM <= " + limit;
        } else {
            sql += " WHERE ROWNUM <= " + limit;
        }

        java.sql.Statement stmt = null;
        java.sql.ResultSet rs = null;
        try {
            stmt = conn.createStatement();
            stmt.setMaxRows(limit);
            WcUtil.log("type-data SQL: " + sql);
            rs = stmt.executeQuery(sql);
            java.sql.ResultSetMetaData meta = rs.getMetaData();
            int colCount = meta.getColumnCount();
            List<Map<String, Object>> rows = new ArrayList<Map<String, Object>>();
            while (rs.next() && rows.size() < limit) {
                Map<String, Object> row = new LinkedHashMap<String, Object>();
                for (int i = 1; i <= colCount; i++) {
                    String colName = meta.getColumnName(i);
                    Object val = rs.getObject(i);
                    if (val instanceof java.sql.Blob) {
                        row.put(colName, "[BLOB]");
                    } else if (val instanceof java.sql.Clob) {
                        java.sql.Clob clob = (java.sql.Clob) val;
                        long clobLen = clob.length();
                        if (clobLen > 4096) {
                            row.put(colName, "[CLOB " + clobLen + " chars]");
                        } else {
                            row.put(colName, clob.getSubString(1, (int) clobLen));
                        }
                    } else {
                        row.put(colName, val != null ? String.valueOf(val) : null);
                    }
                }
                rows.add(row);
            }
            return rows;
        } finally {
            if (rs != null) try { rs.close(); } catch (Throwable ignored) {}
            if (stmt != null) try { stmt.close(); } catch (Throwable ignored) {}
        }
    }

    /**
     * Basic WHERE syntax check: reject trailing operators and unbalanced parens.
     */
    private static String validateWhereClause(String whereClause) {
        String upper = whereClause.toUpperCase().trim();
        String[] trailingTokens = {
                ">=", "<=", "<>", "!=", "=", ">", "<",
                "AND", "OR", "NOT", "IN", "LIKE", "BETWEEN", "IS", "NULL",
                "(", ","
        };
        for (int i = 0; i < trailingTokens.length; i++) {
            String tok = trailingTokens[i];
            if (upper.endsWith(tok)) {
                throw new IllegalArgumentException(
                        "WHERE clause ends with incomplete token '" + tok
                                + "'; current whereClause: [" + whereClause + "]");
            }
        }
        int open = 0;
        for (int i = 0; i < whereClause.length(); i++) {
            char c = whereClause.charAt(i);
            if (c == '(') open++;
            else if (c == ')') open--;
        }
        if (open != 0) {
            throw new IllegalArgumentException(
                    "WHERE clause has unbalanced parentheses (delta=" + open
                            + "); current whereClause: [" + whereClause + "]");
        }
        return whereClause;
    }
}
