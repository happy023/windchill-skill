import com.sun.jdi.Bootstrap;
import com.sun.jdi.ReferenceType;
import com.sun.jdi.VirtualMachine;
import com.sun.jdi.VirtualMachineManager;
import com.sun.jdi.connect.AttachingConnector;
import com.sun.jdi.connect.Connector;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

/**
 * HotSwap - attach to a remote JVM over JDWP and call {@code redefineClasses}
 * to hot-swap a single class (no MethodServer restart).
 *
 * <p>Usage:<pre>
 * java -cp hotswap.jar[;%JAVA_HOME%/lib/tools.jar] HotSwap &lt;host&gt; &lt;port&gt; &lt;className&gt; &lt;classFile&gt;
 * </pre>
 *
 * <p>JDK 8 needs tools.jar on the classpath; JDK 9+ ships jdk.jdi and needs no extra jar.
 *
 * <p>Output protocol: stdout prints {@code HOTSWAP_OK} on success,
 * {@code HOTSWAP_ERR: ...} on failure.
 */
public class HotSwap {

    private static final int ATTACH_TIMEOUT_MS = 30_000;

    @SuppressWarnings("restriction")
    public static void main(String[] args) {
        if (args.length < 4) {
            System.err.println("Usage: HotSwap <host> <port> <className> <classFilePath>");
            System.exit(1);
        }

        String host = args[0];
        int port;
        try {
            port = Integer.parseInt(args[1]);
        } catch (NumberFormatException e) {
            System.err.println("HOTSWAP_ERR: invalid port: " + args[1]);
            System.exit(2);
            return;
        }
        String className = args[2];
        String classFilePath = args[3];

        byte[] newBytes;
        try {
            newBytes = Files.readAllBytes(Paths.get(classFilePath));
        } catch (Exception e) {
            String msg = e.getMessage();
            System.err.println(
                "HOTSWAP_ERR: cannot read class file: " + classFilePath
                + " - " + (msg != null ? msg : e.toString())
            );
            System.exit(3);
            return;
        }

        VirtualMachine vm = null;
        try {
            vm = attach(host, port);
            int count = redefine(vm, className, newBytes);
            System.out.println("HOTSWAP_OK");
            System.out.println("Redefined " + className + " in " + count + " class loader(s)");
        } catch (Exception e) {
            System.err.println("HOTSWAP_ERR: " + e.getMessage());
            System.exit(4);
        } finally {
            if (vm != null) {
                try {
                    vm.dispose();
                } catch (Exception ignored) {
                    // best-effort disconnect
                }
            }
        }
    }

    @SuppressWarnings("restriction")
    private static VirtualMachine attach(String host, int port) throws Exception {
        VirtualMachineManager vmm = Bootstrap.virtualMachineManager();
        AttachingConnector connector = null;
        for (AttachingConnector c : vmm.attachingConnectors()) {
            if ("com.sun.jdi.SocketAttach".equals(c.name())) {
                connector = c;
                break;
            }
        }
        if (connector == null) {
            throw new RuntimeException(
                "No SocketAttach connector found - is tools.jar (JDK 8) or jdk.jdi module (JDK 9+) available?"
            );
        }

        Map<String, Connector.Argument> args = connector.defaultArguments();
        args.get("hostname").setValue(host);
        args.get("port").setValue(String.valueOf(port));
        Connector.Argument timeoutArg = args.get("timeout");
        if (timeoutArg != null) {
            timeoutArg.setValue(String.valueOf(ATTACH_TIMEOUT_MS));
        }

        return connector.attach(args);
    }

    @SuppressWarnings("restriction")
    private static int redefine(VirtualMachine vm, String className, byte[] newBytes) throws Exception {
        List<ReferenceType> classes = vm.classesByName(className);
        if (classes.isEmpty()) {
            throw new RuntimeException(
                "Class not found in remote VM: " + className
                + " - call a method that uses this class on the target JVM, then retry hot-deploy"
            );
        }

        Map<ReferenceType, byte[]> map = new HashMap<>();
        for (ReferenceType rt : classes) {
            map.put(rt, newBytes);
        }

        vm.redefineClasses(map);
        return classes.size();
    }
}
