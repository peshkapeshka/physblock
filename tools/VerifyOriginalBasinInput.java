// Independent, headless fixture for the original Create 6.0.10-280 and its
// matching mapped Minecraft 1.21.1 / NeoForge 21.1.228 JARs, Java 21.
// Does not start or load a game world. Compile with -proc:none; run on the
// original runtime classpath including the pinned vanilla version.json.
import java.util.List;
import java.util.Map;
import net.minecraft.SharedConstants;
import net.minecraft.core.NonNullList;
import net.minecraft.core.component.DataComponents;
import net.minecraft.network.chat.Component;
import net.minecraft.server.Bootstrap;
import net.minecraft.world.item.Item;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.item.crafting.CraftingBookCategory;
import net.minecraft.world.item.crafting.CraftingInput;
import net.minecraft.world.item.crafting.ShapelessRecipe;
import net.neoforged.fml.loading.LoadingModList;
import net.neoforged.neoforge.items.ItemStackHandler;
import com.simibubi.create.foundation.recipe.DummyCraftingContainer;

public class VerifyOriginalBasinInput {
    private static void check(Item item, Item shell, int units) {
        var source = new ItemStack(item, units);
        source.set(DataComponents.CUSTOM_NAME, Component.literal("Fixture"));
        var handler = new ItemStackHandler(1);
        handler.setStackInSlot(0, source);
        var container = new DummyCraftingContainer(handler, new int[]{units});
        var basin = container.asCraftInput();
        // Ordinary shaped and shapeless recipes both inherit the default
        // NeoForge Recipe.getRemainingItems. The output itself is not used.
        var ordinary = new ShapelessRecipe("", CraftingBookCategory.MISC,
            new ItemStack(Items.BREAD), NonNullList.create());
        var handGrid = CraftingInput.of(units == 4 ? 2 : 1, units == 4 ? 2 : 1,
            java.util.Collections.nCopies(units, source.copyWithCount(1)));
        var reference = ordinary.getRemainingItems(handGrid);
        if (container.getContainerSize() != units ||
            !container.getItem(0).getHoverName().getString().equals("Fixture") ||
            basin != CraftingInput.EMPTY || !ordinary.getRemainingItems(basin).isEmpty() ||
            reference.size() != units || !reference.stream().allMatch(s -> s.is(shell) &&
                s.getCount() == 1 && s.get(DataComponents.CUSTOM_NAME) == null)) {
            throw new AssertionError("Original container semantics differ from expected");
        }
        System.out.printf("count=%d, dummy=%dx%d, basin remainders=%d, workbench remainders=%d%n",
            units, container.getWidth(), container.getHeight(),
            ordinary.getRemainingItems(basin).size(), reference.size());
    }
    public static void main(String[] args) {
        LoadingModList.of(List.of(), List.of(), List.of(), List.of(), Map.of());
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        check(Items.WATER_BUCKET, Items.BUCKET, 1);
        check(Items.HONEY_BOTTLE, Items.GLASS_BOTTLE, 4);
    }
}
