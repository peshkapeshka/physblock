// Headless regression for Create 6.0.10-280's actual unfiltered drain path.
// Run against the same pinned JARs as VerifyOriginalBasinInput, Java 21.
import java.util.List;
import java.util.Map;
import net.minecraft.SharedConstants;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.level.material.Fluids;
import net.neoforged.fml.loading.LoadingModList;
import net.neoforged.neoforge.fluids.FluidStack;
import net.neoforged.neoforge.fluids.capability.IFluidHandler.FluidAction;
import net.neoforged.neoforge.fluids.capability.templates.FluidTank;
import com.simibubi.create.foundation.fluid.CombinedTankWrapper;

public class VerifyOriginalBasinSponge {
    public static void main(String[] args) {
        LoadingModList.of(List.of(), List.of(), List.of(), List.of(), Map.of());
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        FluidTank waterOut = new FluidTank(1000);
        waterOut.setFluid(new FluidStack(Fluids.WATER, 321));
        FluidTank lavaOut = new FluidTank(1000);
        lavaOut.setFluid(new FluidStack(Fluids.LAVA, 147));
        FluidTank lavaIn = new FluidTank(1000);
        lavaIn.setFluid(new FluidStack(Fluids.LAVA, 480));
        FluidTank waterIn = new FluidTank(1000);
        waterIn.setFluid(new FluidStack(Fluids.WATER, 334));
        var output = new CombinedTankWrapper(waterOut,lavaOut).enforceVariety();
        var input = new CombinedTankWrapper(lavaIn,waterIn).enforceVariety();
        var basin = new CombinedTankWrapper(output,input);
        var tanks = List.of(waterOut,lavaOut,lavaIn,waterIn);
        basin.drain(Integer.MAX_VALUE, FluidAction.SIMULATE);
        if (!tanks.stream().map(FluidTank::getFluidAmount).toList().equals(List.of(321,147,480,334)))
            throw new AssertionError("simulation mutated the source");
        var result = basin.drain(Integer.MAX_VALUE, FluidAction.EXECUTE);
        if (!tanks.stream().map(FluidTank::getFluidAmount).toList().equals(List.of(0,0,0,0)))
            throw new AssertionError("not all original tank segments drained");
        if (!result.is(Fluids.WATER) || result.getAmount() != 321)
            throw new AssertionError("different original accumulator");
        System.out.println("unfiltered basin drain: all four 1000mB tanks emptied; returned accumulator is water x321");
    }
}
