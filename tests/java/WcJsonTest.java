package ext.wccli;

public final class WcJsonTest {
    public static void main(String[] args) {
        String json = "{\"name\":\"中文\\n\",\"n\":[0,-2,1.5,true,null]}";
        if (!json.equals(WcJson.write(WcJson.parse(json)))) throw new AssertionError(json);
        if (!Double.valueOf(-0.01).equals(WcJson.parse("-1e-2"))) throw new AssertionError();
        for (String bad : new String[]{"+1", "01", ".3", "1.", "1e+", "1e999", "\"\\q\"", "\"a\nb\"", "\"\\u+123\""}) {
            try {
                WcJson.parse(bad);
                throw new AssertionError(bad);
            } catch (IllegalArgumentException expected) {
                // Reject invalid JSON.
            }
        }
        try {
            WcJson.write(Double.NaN);
            throw new AssertionError("NaN");
        } catch (IllegalArgumentException expected) {
            // No invalid output on the wire.
        }
    }
}
