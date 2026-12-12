package ext.wccli;

import java.io.PrintStream;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Hashtable;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.Vector;

import com.ptc.core.lwc.common.AttributeTemplateFlavor;
import com.ptc.core.lwc.common.view.AttributeDefinitionReadView;
import com.ptc.core.lwc.common.view.AttributeDefinitionWriteView;
import com.ptc.core.lwc.common.view.DatatypeReadView;
import com.ptc.core.lwc.common.view.PropertyDefinitionReadView;
import com.ptc.core.lwc.common.view.PropertyValueReadView;
import com.ptc.core.lwc.common.view.PropertyValueWriteView;
import com.ptc.core.lwc.common.view.TypeDefinitionReadView;
import com.ptc.core.lwc.common.view.TypeDefinitionWriteView;
import com.ptc.core.lwc.server.TypeDefinitionLoader;
import com.ptc.core.lwc.server.cache.DatatypeManager;
import com.ptc.core.lwc.server.cache.PropertyDefinitionManager;
import com.ptc.core.lwc.server.cache.TypeDefinitionManager;
import com.ptc.core.meta.common.TypeIdentifier;

import wt.fc.ObjectIdentifier;
import wt.iba.definition.DefinitionLoaderWithCache;
import wt.iba.definition.litedefinition.AttributeDefDefaultView;
import wt.iba.definition.service.IBADefinitionHelper;
import wt.inf.container.WTContainerRef;
import wt.org.OrganizationServicesHelper;
import wt.org.WTPrincipal;
import wt.session.SessionContext;
import wt.session.SessionHelper;
import wt.session.SessionServerHelper;
import wt.util.WTException;

/**
 * Windchill type attribute operations via Java API (no LoadFileSet XML).
 *
 * <p>Primary path: {@link TypeDefinitionManager#updateTypeDef} with WriteViews.
 * Fallback: {@link TypeDefinitionLoader} handlers (same as LoadFileSet).
 * IBA soft attributes are created first via {@link DefinitionLoaderWithCache}.
 *
 * <p>Uses direct Windchill API calls (JDK 1.7). Thin reflection only where
 * SessionManager method availability differs across versions.
 */
public final class WcTypeAttr {

    private static final String IBA_ORGANIZER = "WCCLI";
    private static final String ATT_DEF_IBA =
            "com.ptc.core.lwc.server.LWCIBAAttDefinition";
    private static final String ATT_DEF_HARD =
            "com.ptc.core.lwc.server.LWCHardAttDefinition";

    private WcTypeAttr() {}

    // ---- type-attr-add (via API) ----

    public static int doTypeAttrAdd(
            PrintStream out,
            String typeName,
            String attrName,
            String dataType,
            String displayName,
            boolean isIBA,
            boolean isMultiValue,
            String asUser
    ) {
        boolean prevEnforced = true;
        boolean accessTouched = false;
        try {
            prevEnforced = SessionServerHelper.manager.setAccessEnforced(false);
            accessTouched = true;
        } catch (Throwable t) {
            WcUtil.log("type-attr-add: setAccessEnforced unavailable: " + t.getMessage());
        }
        try {
            bindEffectivePrincipal(asUser);
            String javaType = resolveJavaType(dataType);
            String typeDn = typeDisplayName(attrName, displayName);
            String ibaDn = globalDisplayName(attrName, typeDn);
            String method = addAttributeViaAPI(typeName, attrName, javaType, ibaDn, typeDn, isIBA, isMultiValue);
            Map<String, Object> payload = new LinkedHashMap<String, Object>();
            payload.put("typeName", typeName);
            payload.put("attrName", attrName);
            payload.put("dataType", javaType);
            payload.put("displayName", typeDn);
            if (isIBA) {
                payload.put("ibaDisplayName", ibaDn);
            }
            payload.put("iba", Boolean.valueOf(isIBA));
            payload.put("multiValue", Boolean.valueOf(isMultiValue));
            payload.put("method", method);
            WcUtil.emitOk(out, payload);
            return 0;
        } catch (Throwable t) {
            Throwable root = unwrap(t);
            WcUtil.emitErr(out,
                    "Failed to add attribute via API: " + typeName + "." + attrName
                    + " - " + root.getClass().getSimpleName() + ": " + root.getMessage(),
                    root);
            return 1;
        } finally {
            if (accessTouched) {
                try {
                    SessionServerHelper.manager.setAccessEnforced(prevEnforced);
                } catch (Throwable ignored) {}
            }
        }
    }

    private static String addAttributeViaAPI(
            String typeName,
            String attrName,
            String javaType,
            String ibaDisplayName,
            String typeDisplayName,
            boolean isIBA,
            boolean isMultiValue
    ) throws Exception {
        if (isIBA) {
            ensureIBADefinition(attrName, ibaDisplayName, javaType);
        }

        // Primary: TypeDefinitionManager (works on WC 10.2 modeled roots).
        try {
            addViaTypeDefinitionManager(typeName, attrName, javaType, typeDisplayName, isIBA, isMultiValue);
            WcUtil.log("type-attr-add: attribute " + attrName
                    + " added to " + typeName + " via TypeDefinitionManager"
                    + " typeDn=" + typeDisplayName
                    + (isIBA ? (" ibaDn=" + ibaDisplayName) : ""));
            return "TypeDefinitionManager";
        } catch (Throwable mgrEx) {
            WcUtil.log("type-attr-add: TypeDefinitionManager failed ("
                    + brief(unwrap(mgrEx)) + "), trying TypeDefinitionLoader");
            addViaTypeDefinitionLoader(typeName, attrName, javaType, typeDisplayName, isIBA, isMultiValue);
            WcUtil.log("type-attr-add: attribute " + attrName
                    + " added to " + typeName + " via TypeDefinitionLoader");
            return "TypeDefinitionLoader";
        }
    }

    /**
     * Type attribute display name is the label only (no logical-name suffix).
     * -d may be "label" or "label(logicalName)".
     */
    static String typeDisplayName(String attrName, String displayName) {
        if (displayName == null) {
            return displayName;
        }
        String trimmed = displayName.trim();
        if (attrName == null || attrName.length() == 0) {
            return trimmed;
        }
        String name = attrName.trim();
        int open = trimmed.lastIndexOf('(');
        if (open > 0 && trimmed.charAt(trimmed.length() - 1) == ')') {
            String inside = trimmed.substring(open + 1, trimmed.length() - 1).trim();
            if (name.equals(inside)) {
                String base = trimmed.substring(0, open).trim();
                if (base.length() > 0) {
                    return base;
                }
            }
        }
        return trimmed;
    }

    /**
     * Global reusable IBA display name is "label(logicalName)" for Type Manager search.
     */
    static String globalDisplayName(String attrName, String typeDisplayName) {
        if (typeDisplayName == null) {
            return typeDisplayName;
        }
        if (attrName == null || attrName.trim().length() == 0) {
            return typeDisplayName;
        }
        String name = attrName.trim();
        String suffix = "(" + name + ")";
        if (typeDisplayName.endsWith(suffix)) {
            return typeDisplayName;
        }
        return typeDisplayName + suffix;
    }

    // ---- IBA definition (global attribute pool) ----

    @SuppressWarnings({"rawtypes", "unchecked"})
    private static void ensureIBADefinition(
            String attrName, String displayName, String javaType
    ) throws Exception {
        if (findIBADefView(attrName) != null) {
            WcUtil.log("type-attr-add: IBA already exists: " + attrName);
            return;
        }

        Hashtable orgNv = new Hashtable();
        orgNv.put("name", IBA_ORGANIZER);
        orgNv.put("hierarchyDisplayName", IBA_ORGANIZER);
        orgNv.put("organizerPaths", "");
        orgNv.put("definitionPaths", "");
        orgNv.put("display_name", "");
        orgNv.put("description", "");
        orgNv.put("data_type", "ORG");
        orgNv.put("QoMName", "");
        orgNv.put("nameValuePairs", "");
        orgNv.put("logicalIdentifier", "");
        DefinitionLoaderWithCache.createAttrDefinizer(
                orgNv, new Hashtable(), new Vector());

        Hashtable nv = new Hashtable();
        nv.put("name", attrName);
        nv.put("hierarchyDisplayName", displayName);
        nv.put("organizerPaths", IBA_ORGANIZER);
        nv.put("definitionPaths", "");
        nv.put("display_name", displayName);
        nv.put("description", displayName);
        nv.put("data_type", resolveIBADataType(javaType));
        nv.put("QoMName", "");
        nv.put("nameValuePairs", "");
        nv.put("logicalIdentifier", attrName);

        Hashtable returnObjs = new Hashtable();
        Vector errors = new Vector();
        Boolean ok = DefinitionLoaderWithCache.createAttrDefinizer(nv, returnObjs, errors);
        if (ok != null && !ok.booleanValue()) {
            throw new Exception("createAttrDefinizer failed for " + attrName + ": " + errors);
        }
        if (errors != null && !errors.isEmpty()) {
            String msg = String.valueOf(errors);
            if (msg.indexOf("already") < 0 && msg.indexOf("Already") < 0) {
                throw new Exception("createAttrDefinizer errors for " + attrName + ": " + msg);
            }
        }
        WcUtil.log("type-attr-add: IBA definition created: " + attrName);
    }

    private static AttributeDefDefaultView findIBADefView(String attrName) {
        try {
            Object view = IBADefinitionHelper.service.getAttributeDefDefaultViewByPath(attrName);
            if (view instanceof AttributeDefDefaultView) {
                return (AttributeDefDefaultView) view;
            }
        } catch (Throwable ignored) {}
        try {
            Object cached = DefinitionLoaderWithCache.getFromAHCache(attrName, true);
            if (cached instanceof AttributeDefDefaultView) {
                return (AttributeDefDefaultView) cached;
            }
        } catch (Throwable ignored) {}
        return null;
    }

    // ---- Primary: TypeDefinitionManager.updateTypeDef ----

    private static void addViaTypeDefinitionManager(
            String typeName,
            String attrName,
            String javaType,
            String displayName,
            boolean isIBA,
            boolean isMultiValue
    ) throws Exception {
        TypeDefinitionManager mgr = TypeDefinitionManager.getTypeDefinitionManagerInstance();
        TypeDefinitionReadView readView = mgr.getTypeDefView(typeName);
        if (readView == null) {
            throw new Exception("TypeDefinition not found: " + typeName);
        }

        TypeDefinitionWriteView typeWrite = typeReadToWriteView(readView);
        typeWrite.setUpdateCount(readView.getUpdateCount());

        AttributeDefinitionReadView existing = readView.getAttributeByName(attrName);
        if (existing != null) {
            WcUtil.log("type-attr-add: attribute already on type; updating display props name="
                    + attrName);
            AttributeDefinitionWriteView aw =
                    (AttributeDefinitionWriteView) existing.getWritableView();
            applyDisplayProperties(aw, displayName, readView);
            typeWrite.setAttribute(aw);
            mgr.updateTypeDef(typeWrite);
            verifyAttributeDisplayName(mgr, typeName, attrName);
            return;
        }

        typeWrite.setAddNewAttsToDefGrp(true);
        AttributeDefinitionWriteView created =
                newAttributeWriteView(readView, attrName, javaType, displayName, isIBA, isMultiValue);
        typeWrite.setAttribute(created);
        mgr.updateTypeDef(typeWrite);
        verifyAttributeDisplayName(mgr, typeName, attrName);
    }

    private static void applyDisplayProperties(
            AttributeDefinitionWriteView aw,
            String displayName,
            TypeDefinitionReadView typeReadView
    ) throws Exception {
        PropertyValueWriteView displayProp =
                buildAttributeProperty("displayName", displayName, typeReadView);
        if (displayProp != null) {
            aw.setProperty(displayProp);
        }
        PropertyValueWriteView descProp =
                buildAttributeProperty("description", displayName, typeReadView);
        if (descProp != null) {
            aw.setProperty(descProp);
        }
    }

    private static void verifyAttributeDisplayName(
            TypeDefinitionManager mgr, String typeName, String attrName
    ) {
        try {
            TypeDefinitionReadView tv = mgr.getTypeDefView(typeName);
            if (tv == null) return;
            AttributeDefinitionReadView att = tv.getAttributeByName(attrName);
            if (att == null) {
                WcUtil.log("type-attr-add: verify missing attribute " + attrName);
                return;
            }
            PropertyValueReadView dn = att.getPropertyValueByName("displayName");
            if (dn == null) {
                WcUtil.log("type-attr-add: verify displayName prop still null for " + attrName);
            } else {
                WcUtil.log("type-attr-add: verify displayName value=" + dn.getValue()
                        + " zh=" + dn.getValue(Locale.SIMPLIFIED_CHINESE, true)
                        + " holder=" + safeHolder(dn.getPropDef()));
            }
        } catch (Throwable t) {
            WcUtil.log("type-attr-add: verify failed: " + brief(unwrap(t)));
        }
    }

    /**
     * WC 10.2 TypeDefinitionWriteView collection order is fixed:
     * props, attrs, layouts. Prefer 16-arg ctor (keeps ReadViewIdentifier).
     */
    @SuppressWarnings("rawtypes")
    private static TypeDefinitionWriteView typeReadToWriteView(TypeDefinitionReadView readView)
            throws WTException {
        String name = readView.getName();
        boolean deleted = readView.isDeleted();
        WTContainerRef orgRef = readView.getOrgRef();
        ObjectIdentifier parentId = readView.getParentId();
        Collection props = readView.getAllProperties();
        Collection attrs = readView.getAllAttributes();
        Collection layouts = readView.getAllLayouts();
        boolean sync = readView.isSynchronized();
        TypeIdentifier typeIdent = readView.getTypeIdentifier();
        boolean typed = readView.isTyped();
        boolean subTypeable = readView.isSubTypeable();
        boolean isProtected = readView.isProtected();
        boolean modeled = readView.isModeled();
        AttributeTemplateFlavor flavor = readView.getAttTemplateFlavor();
        String namespace = readView.getNamespace();

        if (props == null) props = new ArrayList();
        if (attrs == null) attrs = new ArrayList();
        if (layouts == null) layouts = new ArrayList();

        WcUtil.log("type-attr-add: WriteView 16-arg full name=" + name
                + " attrs=" + attrs.size()
                + " props=" + props.size()
                + " layouts=" + layouts.size());

        return new TypeDefinitionWriteView(
                name,
                deleted,
                orgRef,
                parentId,
                props,
                attrs,
                layouts,
                sync,
                typeIdent,
                readView.getReadViewIdentifier(),
                typed,
                subTypeable,
                isProtected,
                modeled,
                flavor,
                namespace);
    }

    @SuppressWarnings("rawtypes")
    private static AttributeDefinitionWriteView newAttributeWriteView(
            TypeDefinitionReadView typeReadView,
            String attrName,
            String javaType,
            String displayName,
            boolean isIBA,
            boolean isMultiValue
    ) throws Exception {
        DatatypeReadView datatypeView = resolveDatatypeView(javaType, typeReadView);
        if (datatypeView == null) {
            throw new Exception("Datatype not found for javaType=" + javaType);
        }

        AttributeDefDefaultView ibaView = null;
        if (isIBA) {
            ibaView = findIBADefView(attrName);
            if (ibaView == null) {
                throw new Exception("IBA definition not found after create: " + attrName);
            }
        }

        Collection props = new ArrayList();
        PropertyValueWriteView displayProp =
                buildAttributeProperty("displayName", displayName, typeReadView);
        if (displayProp != null) {
            props.add(displayProp);
        }
        PropertyValueWriteView descProp =
                buildAttributeProperty("description", displayName, typeReadView);
        if (descProp != null) {
            props.add(descProp);
        }

        String attDefClass = resolveAttDefClass(isIBA, typeReadView);
        // WC 10.2: (attDefClass, name, ...), NOT (name, attDefClass).
        AttributeDefinitionWriteView created = new AttributeDefinitionWriteView(
                attDefClass,
                attrName,
                datatypeView,
                ibaView,
                null,
                null,
                null,
                props,
                false,
                new ArrayList());
        applyDisplayProperties(created, displayName, typeReadView);
        setMultiValueQuietly(created, isMultiValue);
        WcUtil.log("type-attr-add: AttributeDefinitionWriteView attDefClass="
                + attDefClass + " name=" + attrName
                + " props=" + props.size()
                + " displayProp=" + (displayProp != null)
                + " descProp=" + (descProp != null));
        return created;
    }

    /**
     * Apply single/multi value constraint on the type attribute WriteView.
     * AttributeDefinitionWriteView#setMultiValue(boolean) exists on WC 10.2+;
     * use reflection so a missing method never breaks the add path on other
     * versions (thin reflection, same policy as session binding).
     */
    private static void setMultiValueQuietly(
            AttributeDefinitionWriteView aw, boolean multiValue) {
        try {
            Method m = AttributeDefinitionWriteView.class.getMethod(
                    "setMultiValue", boolean.class);
            m.invoke(aw, Boolean.valueOf(multiValue));
            WcUtil.log("type-attr-add: multiValue=" + multiValue
                    + " applied via AttributeDefinitionWriteView.setMultiValue");
        } catch (Throwable t) {
            WcUtil.log("type-attr-add: setMultiValue unavailable or failed ("
                    + brief(unwrap(t)) + "); keeping view default");
        }
    }

    @SuppressWarnings("rawtypes")
    private static String resolveAttDefClass(boolean isIBA, TypeDefinitionReadView typeReadView) {
        Collection attrs = typeReadView.getAllAttributes();
        if (attrs != null) {
            Iterator it = attrs.iterator();
            while (it.hasNext()) {
                AttributeDefinitionReadView att = (AttributeDefinitionReadView) it.next();
                boolean attIsIba = att.getIBARefView() != null;
                if (attIsIba != isIBA) continue;
                String cls = att.getAttDefClass();
                if (cls != null && cls.length() > 0) {
                    return cls;
                }
            }
        }
        return isIBA ? ATT_DEF_IBA : ATT_DEF_HARD;
    }

    @SuppressWarnings("rawtypes")
    private static DatatypeReadView resolveDatatypeView(
            String javaType, TypeDefinitionReadView typeReadView
    ) throws WTException {
        DatatypeManager dtMgr = DatatypeManager.getDataTypeDefinitionManagerInstance();
        String simple = javaType;
        int dot = javaType.lastIndexOf('.');
        if (dot >= 0 && dot + 1 < javaType.length()) {
            simple = javaType.substring(dot + 1);
        }
        String[] candidates = new String[] {
                javaType,
                simple,
                simple.toLowerCase(),
                "java.lang." + simple,
                "String".equals(simple) ? "java.lang.String" : null,
                "Boolean".equals(simple) ? "java.lang.Boolean" : null,
                "Integer".equals(simple) ? "java.lang.Long" : null,
                "Long".equals(simple) ? "java.lang.Long" : null,
                "Double".equals(simple) ? "java.lang.Double" : null,
                "Float".equals(simple) ? "java.lang.Double" : null,
                "Timestamp".equals(simple) ? "java.sql.Timestamp" : null
        };
        for (int i = 0; i < candidates.length; i++) {
            if (candidates[i] == null) continue;
            DatatypeReadView v = dtMgr.getDatatypeView(candidates[i]);
            if (v != null) {
                WcUtil.log("type-attr-add: datatype resolved via name=" + candidates[i]);
                return v;
            }
        }

        Collection attrs = typeReadView.getAllAttributes();
        if (attrs != null) {
            Iterator it = attrs.iterator();
            while (it.hasNext()) {
                AttributeDefinitionReadView att = (AttributeDefinitionReadView) it.next();
                DatatypeReadView dt = att.getDatatype();
                if (dt == null) continue;
                String dtName = dt.getName();
                if (dtName == null) continue;
                if (dtName.equals(javaType) || dtName.equals(simple)
                        || dtName.endsWith("." + simple)
                        || (simple.equals("String") && dtName.indexOf("String") >= 0)
                        || (simple.equals("Boolean") && dtName.indexOf("Boolean") >= 0)
                        || (simple.equals("Long") && dtName.indexOf("Long") >= 0)
                        || (simple.equals("Integer") && (dtName.indexOf("Long") >= 0
                                || dtName.indexOf("Integer") >= 0))
                        || (simple.equals("Double") && dtName.indexOf("Double") >= 0)
                        || (simple.equals("Timestamp") && dtName.indexOf("Timestamp") >= 0)) {
                    WcUtil.log("type-attr-add: datatype stolen from existing att, name="
                            + dtName);
                    return dt;
                }
            }
        }

        try {
            Set all = dtMgr.getAllDatatypeViews();
            WcUtil.log("type-attr-add: known datatypes=" + summarizeDatatypeNames(all));
        } catch (Throwable ignored) {}
        return null;
    }

    @SuppressWarnings("rawtypes")
    private static String summarizeDatatypeNames(Collection all) {
        if (all == null) return "null";
        StringBuilder sb = new StringBuilder();
        int n = 0;
        Iterator it = all.iterator();
        while (it.hasNext() && n < 30) {
            DatatypeReadView dt = (DatatypeReadView) it.next();
            if (n > 0) sb.append(",");
            sb.append(dt.getName());
            n++;
        }
        return sb.toString();
    }

    /**
     * Build an attribute-level property (displayName / description).
     * Must use the ATT holder PropertyDefinition -- TYPE-level displayName from
     * getAllPropertyDefViews is ignored by Type Manager for attributes.
     */
    private static PropertyValueWriteView buildAttributeProperty(
            String propName, String value, TypeDefinitionReadView typeReadView
    ) throws Exception {
        if (value == null || value.length() == 0) {
            return null;
        }
        PropertyDefinitionReadView propDef = resolveAttributePropertyDef(propName, typeReadView);
        if (propDef == null) {
            WcUtil.log("type-attr-add: Attribute PropertyDefinition " + propName
                    + " not found; skip");
            return null;
        }
        WcUtil.log("type-attr-add: using PropertyDef " + propName
                + " holder=" + safeHolder(propDef)
                + " id=" + propDef.getId());

        Map locales = new LinkedHashMap();
        locales.put(Locale.SIMPLIFIED_CHINESE, value);
        locales.put(Locale.US, value);

        PropertyValueWriteView prop = new PropertyValueWriteView(propDef);
        // Match LoadFileSet: isDefault=false, csvvalue + locale_zh_cn both set.
        prop.setDefault(false);
        prop.setValue(value);
        prop.setLocalizedValues(locales);
        prop.setValue(Locale.SIMPLIFIED_CHINESE, value);
        prop.setValue(Locale.US, value);
        return prop;
    }

    private static String safeHolder(PropertyDefinitionReadView propDef) {
        try {
            return String.valueOf(propDef.getPropHolderClass());
        } catch (Throwable t) {
            return "?";
        }
    }

    /**
     * Resolve PropertyDefinition for attributes (not types).
     * Prefer stealing from an existing attribute on the same type.
     */
    @SuppressWarnings("rawtypes")
    private static PropertyDefinitionReadView resolveAttributePropertyDef(
            String propName, TypeDefinitionReadView typeReadView
    ) {
        // 1) Steal from existing attribute -- guaranteed ATT-level definition.
        Collection attrs = typeReadView.getAllAttributes();
        if (attrs != null) {
            Iterator it = attrs.iterator();
            while (it.hasNext()) {
                AttributeDefinitionReadView att = (AttributeDefinitionReadView) it.next();
                PropertyValueReadView pv = att.getPropertyValueByName(propName);
                if (pv == null) continue;
                PropertyDefinitionReadView pd = pv.getPropDef();
                if (pd != null) {
                    WcUtil.log("type-attr-add: PropertyDef stolen from att="
                            + att.getName() + " prop=" + propName
                            + " holder=" + safeHolder(pd));
                    return pd;
                }
            }
        }

        // 2) PropertyDefinitionManager by name + ATT-ish contexts.
        try {
            PropertyDefinitionManager mgr =
                    PropertyDefinitionManager.getPropertyDefinitionManagerInstance();
            String[] contexts = new String[] {
                    "ATT",
                    "Attribute",
                    "com.ptc.core.lwc.server.LWCAttributeDefinition",
                    "com.ptc.core.lwc.server.LWCIBAAttDefinition",
                    "com.ptc.core.lwc.server.LWCHardAttDefinition"
            };
            for (int i = 0; i < contexts.length; i++) {
                try {
                    PropertyDefinitionReadView v = mgr.getPropertyDefView(propName, contexts[i]);
                    if (v != null && isAttributeHolder(v)) {
                        WcUtil.log("type-attr-add: PropertyDef via name/ctx=" + contexts[i]
                                + " holder=" + safeHolder(v));
                        return v;
                    }
                } catch (Throwable ignored) {}
            }

            // 3) Scan all defs; keep only attribute holders.
            Set all = mgr.getAllPropertyDefViews();
            if (all != null) {
                Iterator it = all.iterator();
                while (it.hasNext()) {
                    PropertyDefinitionReadView pd = (PropertyDefinitionReadView) it.next();
                    if (propName.equals(pd.getName()) && isAttributeHolder(pd)) {
                        WcUtil.log("type-attr-add: PropertyDef via getAll filtered prop="
                                + propName + " holder=" + safeHolder(pd));
                        return pd;
                    }
                }
            }
        } catch (Throwable t) {
            WcUtil.log("type-attr-add: PropertyDefinitionManager lookup failed: "
                    + brief(unwrap(t)));
        }
        return null;
    }

    private static boolean isAttributeHolder(PropertyDefinitionReadView pd) {
        try {
            String holder = pd.getPropHolderClass();
            if (holder == null) return false;
            String h = holder.toLowerCase();
            // Reject type-level displayName / description.
            if (h.indexOf("type") >= 0 && h.indexOf("att") < 0) return false;
            return h.indexOf("att") >= 0 || h.indexOf("attribute") >= 0;
        } catch (Throwable t) {
            return false;
        }
    }

    // ---- Fallback: TypeDefinitionLoader ----

    @SuppressWarnings({"rawtypes", "unchecked"})
    private static void addViaTypeDefinitionLoader(
            String typeName,
            String attrName,
            String javaType,
            String displayName,
            boolean isIBA,
            boolean isMultiValue
    ) throws Exception {
        // Loader nv table has no multiValue key (mirrors csvBeginAttributeDefView DTD);
        // the attribute keeps the loader default (single value). Log so a requested
        // multi-value attribute does not silently diverge on the fallback path.
        if (isMultiValue) {
            WcUtil.log("type-attr-add: TypeDefinitionLoader fallback cannot apply "
                    + "multiValue=true; attribute will be single-valued");
        }
        Hashtable returnObjs = new Hashtable();
        Vector errors = new Vector();

        Hashtable iconNv = new Hashtable();
        iconNv.put("iconRoot", "");
        invokeLoader("getIconRoot",
                TypeDefinitionLoader.getIconRoot(iconNv, returnObjs, errors), errors);

        invokeLoader("beginProcessTypes",
                TypeDefinitionLoader.beginProcessTypes(new Hashtable(), returnObjs, errors),
                errors);

        Hashtable typeNv = new Hashtable();
        typeNv.put("name", typeName);
        invokeLoader("beginUpdateTypeDefinition",
                TypeDefinitionLoader.beginUpdateTypeDefinition(typeNv, returnObjs, errors),
                errors);

        Hashtable attrNv = new Hashtable();
        attrNv.put("name", attrName);
        attrNv.put("attDefClass", isIBA ? ATT_DEF_IBA : ATT_DEF_HARD);
        attrNv.put("datatype", javaType);
        attrNv.put("IBA", isIBA ? attrName : "");
        attrNv.put("QoM", "");
        attrNv.put("viewStyle", "");
        attrNv.put("editStyle", "");
        attrNv.put("defaults", "");
        invokeLoader("beginProcessAttributeDefinition",
                TypeDefinitionLoader.beginProcessAttributeDefinition(
                        attrNv, returnObjs, errors),
                errors);

        Hashtable propNv = new Hashtable();
        propNv.put("name", "displayName");
        propNv.put("isDefault", "false");
        propNv.put("value", displayName);
        propNv.put("locale_zh_cn", displayName);
        invokeLoader("processAttributePropertyValue",
                TypeDefinitionLoader.processAttributePropertyValue(
                        propNv, returnObjs, errors),
                errors);

        invokeLoader("endProcessAttributeDefinition",
                TypeDefinitionLoader.endProcessAttributeDefinition(
                        new Hashtable(), returnObjs, errors),
                errors);
        invokeLoader("endUpdateTypeDefinition",
                TypeDefinitionLoader.endUpdateTypeDefinition(
                        new Hashtable(), returnObjs, errors),
                errors);
        invokeLoader("endProcessTypes",
                TypeDefinitionLoader.endProcessTypes(new Hashtable(), returnObjs, errors),
                errors);
    }

    @SuppressWarnings("rawtypes")
    private static void invokeLoader(String step, Boolean ok, Vector errors) throws Exception {
        if (ok != null && !ok.booleanValue()) {
            throw new Exception(step + " returned false: " + errors);
        }
        if (errors != null && !errors.isEmpty()) {
            throw new Exception(step + " errors: " + errors);
        }
        if (errors != null) {
            errors.clear();
        }
    }

    // ---- session binding (thin reflection for version differences) ----

    /**
     * Bind authenticated session principal. Prefer setAuthenticatedPrincipal (WC 10.2);
     * fall back via reflection when the method is absent on other versions.
     */
    private static void bindEffectivePrincipal(String asUser) {
        if (asUser == null || asUser.length() == 0) {
            WcUtil.log("type-attr-add: no asUser to bind");
            return;
        }
        String current = WcUtil.currentPrincipalName();
        if (current != null && current.length() > 0) {
            WcUtil.log("type-attr-add: principal already bound: " + current);
            return;
        }
        try {
            try {
                SessionHelper.manager.setAuthenticatedPrincipal(asUser);
                WcUtil.log("type-attr-add: setAuthenticatedPrincipal(" + asUser
                        + ") ok current=" + WcUtil.currentPrincipalName());
                if (WcUtil.currentPrincipalName() != null) return;
            } catch (Throwable t) {
                WcUtil.log("type-attr-add: setAuthenticatedPrincipal failed: "
                        + brief(unwrap(t)));
            }
            try {
                SessionHelper.manager.setPrincipal(asUser);
                WcUtil.log("type-attr-add: setPrincipal(" + asUser
                        + ") ok current=" + WcUtil.currentPrincipalName());
                if (WcUtil.currentPrincipalName() != null) return;
            } catch (Throwable t) {
                WcUtil.log("type-attr-add: setPrincipal failed: " + brief(unwrap(t)));
            }
            try {
                SessionHelper.manager.setAdministrator();
                WcUtil.log("type-attr-add: setAdministrator ok current="
                        + WcUtil.currentPrincipalName());
            } catch (Throwable t) {
                WcUtil.log("type-attr-add: setAdministrator failed: " + brief(unwrap(t)));
            }
            try {
                WTPrincipal user = OrganizationServicesHelper.manager.getUser(asUser);
                if (user != null) {
                    SessionContext ctx = SessionContext.getContext();
                    if (ctx == null) {
                        ctx = SessionContext.newContext();
                    }
                    ctx.setEffectivePrincipal(user);
                    WcUtil.log("type-attr-add: setEffectivePrincipal ok");
                }
            } catch (Throwable t) {
                WcUtil.log("type-attr-add: setEffectivePrincipal skipped: " + t.getMessage());
            }
        } catch (Throwable t) {
            WcUtil.logError("type-attr-add: bindEffectivePrincipal(" + asUser + ") failed", t);
        }
    }

    private static String brief(Throwable t) {
        if (t == null) return "null";
        String msg = t.getMessage();
        if (msg == null || msg.length() == 0) return t.getClass().getSimpleName();
        if (msg.length() > 120) msg = msg.substring(0, 120);
        return t.getClass().getSimpleName() + ":" + msg;
    }

    private static Throwable unwrap(Throwable t) {
        Throwable cur = t;
        while (cur instanceof java.lang.reflect.InvocationTargetException
                && cur.getCause() != null) {
            cur = cur.getCause();
        }
        return cur;
    }

    // ---- data type resolution ----

    private static String resolveJavaType(String dataType) {
        String dt = dataType.trim().toLowerCase();
        if ("string".equals(dt) || "str".equals(dt)) return "java.lang.String";
        if ("boolean".equals(dt) || "bool".equals(dt)) return "java.lang.Boolean";
        if ("integer".equals(dt) || "int".equals(dt)) return "java.lang.Integer";
        if ("double".equals(dt) || "real".equals(dt)) return "java.lang.Double";
        if ("long".equals(dt)) return "java.lang.Long";
        if ("float".equals(dt)) return "java.lang.Float";
        if ("timestamp".equals(dt)) return "java.sql.Timestamp";
        return dataType;
    }

    private static String resolveIBADataType(String javaType) {
        if ("java.lang.String".equals(javaType)) return "STR";
        if ("java.lang.Boolean".equals(javaType)) return "BOOLEAN";
        if ("java.lang.Integer".equals(javaType) || "java.lang.Long".equals(javaType))
            return "INTEGER";
        if ("java.lang.Double".equals(javaType) || "java.lang.Float".equals(javaType))
            return "FLOAT";
        if ("java.sql.Timestamp".equals(javaType)) return "TIME";
        return "STR";
    }
}
