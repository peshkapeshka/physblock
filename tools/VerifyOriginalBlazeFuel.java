// Run with the original Create 6.0.10-280 and Minecraft 1.21.1 libraries, Java 21.
import com.google.gson.JsonParser;
import com.mojang.serialization.JsonOps;
import com.simibubi.create.api.data.datamaps.BlazeBurnerFuel;
import java.util.List;
import java.util.Objects;

public class VerifyOriginalBlazeFuel {
    record Case(String json, Integer ticks) {}

    public static void main(String[] args) {
        for (Case fixture : List.of(
                new Case("3200", 3200),
                new Case("{\"burn_time\":3200}", 3200),
                new Case("{\"burn_time\":3200.0}", 3200),
                new Case("3.9", 3),
                new Case("2147483648", null),
                new Case("4294967299", 3),
                new Case("-1", null),
                new Case("0", null),
                new Case("\"3200\"", null),
                new Case("true", null),
                new Case("{\"other\":900}", null))) {
            var result = BlazeBurnerFuel.CODEC.parse(JsonOps.INSTANCE, JsonParser.parseString(fixture.json));
            Integer ticks = result.result().map(BlazeBurnerFuel::burnTime).orElse(null);
            if (!Objects.equals(fixture.ticks, ticks)) {
                throw new AssertionError(fixture.json + " wanted " + fixture.ticks + " but got " + result);
            }
            System.out.println(fixture.json + "\t" + (ticks == null ? "reject" : ticks));
        }
    }
}
