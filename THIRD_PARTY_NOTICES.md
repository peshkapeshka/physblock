# Сторонний код

## Sable

Автор — **RyanHCode**, исходный проект: **<https://github.com/ryanhcode/sable>**. Физика тел перенесена из ранней версии
Sable (MIT с требованием указать автора): `src/physics.rs`, `src/rope.rs`, `src/client.rs`, `src/lib.rs` — параметры решателя
и материалов, верёвки, подъёмная сила парусов, плавучесть, удары о блоки, движение игрока вместе с телом.

> # MIT License (with Attribution Requirement)
>
> Copyright (c) 2026 RyanHCode — original Sable project
> <https://github.com/ryanhcode/sable>
>
> Copyright (c) 2026 Sable fork contributors
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> ## Attribution Requirement
>
> As a condition of this license, any use, modification, or distribution of the
> Software, in source or binary form, must:
>
> 1. credit the original author, **RyanHCode**; and
> 2. include a link to the original repository:
>    **<https://github.com/ryanhcode/sable>**
>
> This attribution requirement applies to forks, derivative works, modified
> versions, and redistributed builds. A reasonable place to include it is the
> project README, the mod description, or an in-game credits screen.
>
> ## No Warranty
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

## Create

* `src/engine.rs`, `src/kinetics.rs`, `src/create.rs`, `src/mech.rs`, `src/createui.rs`, `src/bearing.rs`, `src/clicks.rs`, `src/filterdata.rs` и описания блоков в `data/create` — SteamEngineBlock, SteamEngineBlockEntity, SteamEngineRenderer, SteamEngineVisual, SteamEngineValueBox, PoweredShaftBlock, PoweredShaftBlockEntity, KineticBlockEntityRenderer, GeneratingKineticBlockEntity, IWrenchable, WindmillBearingBlockEntity.RotationDirection, SteamJetParticle, SteamJetParticleData, SoundPool, BoilerData, AllBlocks, AllShapes, AllPartialModels, AllCreativeModeTabs (Create 6.0.10, MIT).

Перенос Create 6.0.10 (MIT, ревизия `ac0c444d9828da3453ae8cc65338e8de063286fb`).

* `src/detector.rs`, `src/threshold_ui.rs`, `src/createui.rs`, `src/create.rs`, `src/hatch.rs`, `src/mech.rs` и `src/clicks.rs` — SmartObserverBlock, SmartObserverBlockEntity, DirectedDirectionalBlock, FilteredDetectorFilterSlot, ThresholdSwitchBlock, ThresholdSwitchBlockEntity, ThresholdSwitchObservable, ConfigureThresholdSwitchPacket, ThresholdSwitchScreen, ValueBoxTransform.Sided, ValueBoxRenderer, FilteringBehaviour, ScrollInput, SelectionScrollInput, IconButton, AllGuiTextures, AllIcons. `src/transport.rs`, `src/beltinv.rs`, `src/chainpkg.rs`, `src/fluids.rs`, `src/processing.rs`, `src/bearing.rs` — SmartObserverBlock.onFunnelTransfer, SmartObserverBlockEntity.tick, ThresholdSwitchBlockEntity.updateCurrentLevel, PulleyBlockEntity.getCurrentValue.
* `src/filters.rs`, `src/filterui.rs`, `src/address.rs` — PackageFilterItem, PackageFilterMenu, PackageFilterScreen, FilterItem, FilterItemStack (в том числе PackageFilterItemStack и проверка жидкостей), AbstractFilterScreen, FilterScreenPacket, AddressEditBox.
* `src/placard.rs`, `src/kinetics.rs`, `src/clicks.rs`, `src/lib.rs` — PlacardBlock, PlacardBlockEntity, PlacardRenderer, DeskBellBlock, DeskBellBlockEntity, DeskBellRenderer, AllPartialModels, AllShapes, AllSoundEvents. Объявления блоков и предметов в `data/create` сверены с AllBlocks, AllItems, SmartObserverGenerator и ThresholdSwitchGenerator. Модели, текстуры и звуки загружаются из jar.
* `src/requester.rs`, `src/filters.rs`, `src/filterui.rs`, `src/stocklink.rs`, `src/stockticker.rs`, `src/stockticker_client.rs`, `src/repackager.rs`, `src/package.rs`, `src/mech.rs`, `src/clicks.rs`, `src/create.rs` — RedstoneRequesterBlock, RedstoneRequesterBlockEntity, RedstoneRequesterBlockItem, RedstoneRequesterMenu, RedstoneRequesterScreen, GhostItemMenu, RedstoneRequesterConfigurationPacket, RedstoneRequesterEffectPacket, LogisticallyLinkedBlockItem, StockCheckingBlockEntity, AutoRequestData, PackageOrderRequestPacket, StockKeeperRequestScreen, PackageOrder, BigItemStack, AllDataComponents.
* `src/shop.rs`, `src/stockticker.rs`, `src/createui.rs`, `src/create.rs`, `src/clicks.rs`, `src/kinetics.rs`, `src/lib.rs`, `src/filterdata.rs`, `data/create` — TableClothBlock, TableClothBlockEntity, TableClothBlockItem, TableClothRenderer, TableClothFilteringBehaviour, TableClothFilterSlot, ShoppingListItem, StockTickerInteractionHandler, StockTickerBlockEntity.isKeeperPresent, AutoRequestData, AllDataComponents, AllBlocks, AllItems, AllCreativeModeTabs, AllPartialModels, AllShapes, ValueSettingsBoard.

Механики коробки передач, вентилятора в корпусе, механического ремня, гаечного ключа,
ручки, цепных приводов, водяных колёс и механического пресса с рецептами прессования
(`src/mech.rs`, `src/beltinv.rs`, `src/machines.rs`, части `src/kinetics.rs`), а также правила
построек, шасси, лифт, сборщик вагонеток, механический бур и пила, комбайн, плуг, депо, сопло и часы с кукушкой (`src/contraption.rs`,
`src/elevator.rs`, `src/cart.rs`, `src/actors.rs`, `src/logistics.rs`, `src/fx.rs`, `src/transport.rs`, `src/deployer.rs`, `src/sawing.rs`), хранилище, редстоун-связь, аналоговый рычаг, импульсные повторитель, удлинитель и генератор, триггеры (`src/redstone.rs`), чаша, миксер, жернова,
дробильные колёса, метатель и механическая рука (`src/vault.rs`, `src/redlink.rs`,
`src/processing.rs`, `src/crushing.rs`, `src/ejector.rs`, `src/arm.rs`, жидкости — `src/fluids.rs`: трубы, насос, бак, разливатель, слив), а также система нагрузки сетей (`src/kinetics.rs`, значения — из настроек Create и Create Aeronautics по умолчанию) и подсказки инженерных очков (`src/createui.rs`) перенесены с исходного кода мода Create
(https://github.com/Creators-of-Create/Create). Ассеты Create (модели, текстуры, звуки) в
этот мод не копируются: они берутся из jar-файла Create (`[[jar]]` в horizon-mod.toml) и
остаются под лицензией их авторов (All Rights Reserved). Таблица рецептов помола, дробления, смешивания и прессования
(`src/procrecipes.rs`) составлена по рецептам Create (тот же репозиторий, MIT). Цепной конвейер (`src/chainconv.rs`: соединение цепями, передача вращения, езда на ключе,
отрисовка цепей, поза висящего игрока, подсказка цепей `BlueprintOverlayRenderer`) перенесён с Create. Фильтр предметов и фильтр
атрибутов с их меню, экранами и атрибутами (`src/filters.rs`, `src/filterui.rs`) перенесены с Create;
коробки-посылки (`src/package.rs`: `PackageItem`, `PackageStyles`, `ItemHelper`) и упаковщик (`src/packager.rs`:
`PackagerBlock`, `PackagerBlockEntity`, `PackagerItemHandler`, `PackagerRenderer`, `DefaultUnpackingHandler`,
`RepackagerBlock`, `RepackagerBlockEntity`), переупаковка (`src/repackager.rs`: `PackageRepackageHelper`,
`PackageItem.PackageOrderData`, `PackageOrderWithCrafts`, `PackageOrder`; `src/summary.rs`: `BigItemStack`, `InventorySummary`),
складской передатчик (`src/stocklink.rs`: `PackagerLinkBlock`, `PackagerLinkBlockEntity`, `LogisticallyLinkedBehaviour`,
`LogisticallyLinkedBlockItem`, `LogisticallyLinkedClientHandler`, `LogisticsManager`, `LogisticsNetwork`, `Create.LOGISTICS`,
`PackagingRequest`, `WiFiEffectPacket`, `WiFiParticle`; запросы `PackagerBlockEntity.attemptToSendRequests` в `src/packager.rs`), коробка-сущность
(`src/pkgentity.rs`: `PackageEntity`, `PackageRenderer`, `PackageDestroyPacket`, `PackageItem.useOn/releaseUsing`), коробки на
цепном конвейере (`src/chainpkg.rs`: `ChainConveyorBlockEntity`, `ChainConveyorRoutingTable`, `ChainConveyorPackage`,
`ChainConveyorRenderer`, `ChainPackageInteractionHandler`), шлюзы на ремне (`src/transport.rs`, `src/beltinv.rs`:
`BeltFunnelBlock`, `FunnelItem`, `BeltFunnelInteractionHandler`, `FunnelFilterSlotPositioning`, `FunnelRenderer`, `FlapStuffs`,
`ValueBoxTransform`, `ValueBoxRenderer`), лягушачий порт и почтовые ящики (`src/frogport.rs`: `PackagePortBlockEntity`,
`FrogportBlockEntity`, `PostboxBlockEntity`, `FrogportBlock`, `PostboxBlock`, `PackagePortItem`, `PackagePortTarget`,
`PackagePortAutomationInventoryWrapper`, `PackagePortMenu`, `PackagePortScreen`, `PackagePortConfigurationPacket`,
`PackagePortPlacementPacket`, `PackagePortTargetSelectionHandler`, `FrogportSounds`, `FrogportRenderer`, `PostboxRenderer`) — тоже с Create;
сиденья (`src/seat.rs`: `SeatBlock`, `SeatEntity`; сущностью служит невидимая стойка для брони, так как свою
сущность Horizon возить не даёт), складской тикер и кладовщик (`src/stockticker.rs`, `src/stockticker_client.rs`:
`StockTickerBlock`, `StockTickerBlockEntity`, `StockTickerInteractionHandler`, `StockKeeperRequestScreen`,
`StockKeeperCategoryScreen`, `StockKeeperCategoryMenu`, `PackageOrderRequestPacket`, `LogisticalStockRequestPacket`,
`LogisticalStockResponsePacket`, `StockKeeperLockPacket`, `StockKeeperCategoryHidingPacket`,
`StockKeeperCategoryEditPacket`, `StockKeeperCategoryRefundPacket`, `GhostItemSubmitPacket`, `AddressEditBox`,
`StockTickerBlockEntity.isKeeperPresent` (соседний занятый SeatEntity или `BlazeBurnerBlockEntity`) — тоже с Create.
В `src/stockticker_client.rs` горелка представлена её предметной моделью в окне: Horizon не предоставляет GUI-рендер блока-сущности как у `StockKeeperRequestScreen`;
умный жёлоб (`src/transport.rs`, `src/createui.rs`: `SmartChuteBlock`, `SmartChuteBlockEntity`,
`SmartChuteFilterSlotPositioning`, `SmartChuteRenderer`, `ChuteItemHandler`, `ChuteBlockEntity.handleInput/findEntities`,
`ItemHelper.extract`, `FilteringBehaviour`, `ValueSettingsBehaviour.playFeedbackSound`) — тоже с Create;
корпус ремня (`src/beltcase.rs`: `BeltBlockEntity.casing/covered/setCasingType/setCovered`, `BeltBlock.useItemOn/
onWrenched/updateShape/updateCoverProperty/isBlockCoveringBelt`, `BeltModel`, `BeltGenerator`) и туннели
(`src/tunnel.rs`, `src/beltinv.rs`, `src/createui.rs`: `BeltTunnelBlock`, `BeltTunnelShapes`, `BeltTunnelBlockEntity`,
`BeltTunnelItem`, `BeltTunnelRenderer`, `FlapStuffs`, `TunnelFlapPacket`, `BeltTunnelInteractionHandler`, заслонки из
`BeltInventory.tick`, `BrassTunnelBlock`, `BrassTunnelBlockEntity`, `BrassTunnelItemHandler`, `BrassTunnelFilterSlot`,
`BrassTunnelModeSlot`) — тоже с Create;
входы рецептов промывки и призрачной обработки для атрибутов взяты из рецептов Create. `src/filterdata.rs`
(теги предметов, творческие вкладки, уровни чар) создан `tools/filterdata.py` из данных игры.

```
MIT License

Copyright (c) The Create Team / The Creators of Create

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Ponder / catnip

Логика подсказки установки парусов (src/createui.rs, `sail_offset`) повторяет
`net.createmod.catnip.placement.IPlacementHelper` из https://github.com/Creators-of-Create/Ponder.
Виджеты экрана фильтров (`src/filterui.rs`) повторяют `AbstractSimiWidget` и `FontHelper` оттуда же.
Сопоставление адресов посылок (`src/package.rs`, `glob_matches`) повторяет `net.createmod.catnip.data.Glob` оттуда же.

MIT License

Copyright (c) 2022 The Create Team

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

- `assets/create/blockstates/fluid_pipe.json` — Create's fluid_pipe multipart (MIT), extended with
  connection/rim/drain parts that Create draws from code; models and textures stay in Create's jar.
- `assets/create/blockstates/fluid_tank.json`, `assets/physblock/models/block/tank/*` — generated by
  `tools/gen_tank_models.py`, own geometry modelled on Create's tank (MIT), textures from Create's jar.
- `src/hatch.rs` — item hatch ported from Create (MIT): `ItemHatchBlock` (placement, deposit of the
  held item / whole inventory, open state and close tick), `ItemHatchBlockEntity`,
  `ItemHatchHandler` (sneak clicks reach the block), `HatchFilterSlot` (filter slot position, hit
  test, rotation), `AllShapes.ITEM_HATCH` (shape in `data/create/horizon/block/item_hatch.json`),
  `AllSoundEvents.ITEM_HATCH` (sound pair), `FilteringBehaviour.onShortInteract`/`destroy`.
- `src/creative.rs` — creative crate ported from Create (MIT): `CrateBlock`, `CreativeCrateBlock`,
  `WrenchableDirectionalBlock` (placement), `CreativeCrateBlockEntity` (filter slot, label),
  `BottomlessItemHandler`, `AllShapes.CRATE_BLOCK_SHAPE`.
- `src/factory.rs`, `src/factory_ui.rs` — factory gauge ported from Create (MIT): `FactoryPanelBlock`
  (placement, targeted slot, signal, sneak-wrench removal, sub-panel breaking),
  `FactoryPanelBlockEntity`, `FactoryPanelBehaviour` (storage monitor, requests, restocking,
  redstone input, connections, relocation, value settings, labels), `FactoryPanelBlockItem`,
  `FactoryPanelConnection` (path finding), `FactoryPanelPosition`, `FactoryPanelSlotPositioning`,
  `FactoryPanelSupportBehaviour` (in `src/redlink.rs`), `FactoryPanelConfigurationPacket`,
  `FactoryPanelConnectionPacket`, `FactoryPanelEffectPacket`, `FactoryPanelConnectionHandler`,
  `FactoryPanelRenderer`, `FactoryPanelModel`, `FactoryPanelScreen`, `FactoryPanelSetItemMenu` /
  `FactoryPanelSetItemScreen` (in `src/filters.rs`, `src/filterui.rs`), `RequestPromise`,
  `RequestPromiseQueue`, `LogisticsNetwork.panelPromises` (in `src/stocklink.rs`),
  `PackagerBlockEntity.submitNewArrivals` (in `src/packager.rs`), `ValueBox.ItemValueBox`,
  `AllShapes.FACTORY_PANEL_FALLBACK`. Shapes in `data/create/horizon/block/factory_gauge.json` are
  generated from `FactoryPanelBlock.getShape`; models, textures and sounds stay in the Create jar.
- `src/nixie.rs` — nixie tubes ported from Create (MIT): `DoubleFaceAttachedBlock` (placement),
  `NixieTubeBlock` (name tag / dye on a row, `walkNixies`, `withColor`, `areNixieBlocksEqual`,
  redstone value), `NixieTubeBlockEntity` (redstone strength, custom text per tube),
  `NixieTubeRenderer` (flickering glyphs with shadow and back copy), `DyeHelper` (dye colours),
  `AllShapes.NIXIE_TUBE*` (shapes in `data/create/horizon/block/*nixie_tube.json`, generated).
- `src/controller.rs` — linked controller ported from Create (MIT): `LinkedControllerItem`,
  `LinkedControllerClientHandler`, `LinkedControllerServerHandler`, `LinkedControllerInputPacket`,
  `LinkedControllerBindPacket`, `LinkedControllerPacketBase`, `ControlsUtil.getControls`;
  `LinkedControllerItemRenderer`, `CustomRenderedItemModel`, and `PartialItemModelRenderer` for
  the held controller and the animated buttons shared with the lectern. The animation uses
  `LerpedFloat.Chaser.EXP` from Catnip (MIT). Its menu
  (`LinkedControllerMenu`, `LinkedControllerScreen`) in `src/filters.rs` and `src/filterui.rs`.
- `src/lectern.rs` — lectern controller ported from Create (MIT): `LecternControllerBlock`,
  `LecternControllerBlockEntity`, `LecternControllerRenderer`, `LinkedControllerItemRenderer.render`
  (lectern case).
- `src/rope.rs`, rope winch in `src/kinetics.rs` / `src/create.rs` — rope coupling, winch and rope
  connector behaviour ported from Create Simulated (Creators-of-Aeronautics/Simulated-Project, MIT):
  `RopeStrandHolderBehavior`, `RopeWinchBlockEntity`, config limits (range 40, stretch 0.25, zipline
  angle 85). Block shapes in `data/simulated/horizon/block/rope_*.json` are generated by
  `tools/gen_rope_blocks.py` from the jar's model geometry; models, textures and sounds stay in the
  Simulated jar (All Rights Reserved) and are not copied.
- `src/wheel.rs`, wheel mount in `src/kinetics.rs` / `src/create.rs` / `src/mech.rs` — wheel mount
  and tires ported from Create Offroad (Creators-of-Aeronautics/Simulated-Project, `offroad/`, MIT,
  Copyright (c) The Simulated Team / The Creators of Aeronautics): `WheelMountBlock` (placement,
  tire swap), `WheelMountBlockEntity` (suspension raycasts, spring/damping, drive, braking,
  steering, client spin), `WheelMountRenderer` (telescope/spring/hub layout), `TireLike` radii.
  Models, textures and sounds stay in the Offroad jar (All Rights Reserved), used via `[[jar]]`.
- `src/burner.rs` — blaze burner ported from Create (MIT): `BlazeBurnerBlock`, `BlazeBurnerBlockEntity`,
  `BlazeBurnerRenderer`, `BlazeBurnerBlockItem`, `LitBlazeBurnerBlock`; `HeatCondition.testBlazeBurner`
  and `BasinBlockEntity.getHeatLevelOf` in `src/processing.rs`.
- `src/processing.rs` — Basin side-spout routing, whole fluid output buffering and delivery
  ported from Create 6.0.10 (MIT): `BasinBlockEntity.acceptOutputsInner`,
  `BasinBlockEntity.updateSpoutput`, `BasinBlockEntity.tryClearingSpoutputOverflow` and
  `BasinBlockEntity.canContinueProcessing`. No fluid assets copied.
- `src/processing.rs` — Basin direct vessel use and sponge ported from Create 6.0.10 (MIT):
  `BasinBlock.useItemOn`, `FluidHelper.tryEmptyItemIntoBE`, `FluidHelper.tryFillItemFromBE`,
  `GenericItemFilling`, `GenericItemEmptying`, `CombinedTankWrapper.drain`.
- `src/flapdisplay.rs` (and `Kind::Board` in `src/kinetics.rs`, dispatch in `src/create.rs`) — display
  board ported from Create (MIT): `FlapDisplayBlock`, `FlapDisplayBlockEntity`, `FlapDisplayLayout`,
  `FlapDisplaySection`, `FlapDisplayRenderer`, `DisplayBoardTarget`.
- `src/displaylink.rs` (with helpers in `src/nixie.rs` and `src/address.rs`) — display link ported
  from Create (MIT): `DisplayLinkBlock`, `DisplayLinkBlockEntity`, `LinkWithBulbBlockEntity`,
  `LinkBulbRenderer`, `ClickToLinkBlockItem`, `DisplayLinkBlockItem`, `DisplayLinkConfigurationPacket`,
  `DisplayLinkScreen`, `ModularGuiLine`, `ModularGuiLineBuilder`, `ScrollInput`,
  `SelectionScrollInput`, `DisplaySource`, `SingleLineDisplaySource`,
  `NumericSingleLineDisplaySource`, `PercentOrProgressBarDisplaySource`, `RedstonePowerDisplaySource`,
  `TimeOfDayDisplaySource`, `StopWatchDisplaySource`, `KineticSpeedDisplaySource`,
  `NixieTubeDisplaySource`, `DisplayTarget`, `DisplayTargetStats`, `SignDisplayTarget`,
  `LecternDisplayTarget`, `SingleLineDisplayTarget`, `NixieTubeDisplayTarget`. The GUI texture
  `create:gui/display_link` and all models stay in the Create jar.
  Further sources (Create, MIT): `DeathCounterDisplaySource`, `StatTrackingDisplaySource`, `ScoreboardDisplaySource`,
  `EnchantPowerDisplaySource`, `ItemNameDisplaySource`, `BoilerDisplaySource`,
  `CurrentFloorDisplaySource`, `FillLevelDisplaySource`, `FactoryGaugeDisplaySource`, `CountedItemStackList`, `FluidFormatter`,
  `EntityNameDisplaySource`, `KineticStressDisplaySource`, `AccumulatedItemCountDisplaySource`,
  `ItemThroughputDisplaySource`, `ItemCountDisplaySource`, `ItemListDisplaySource`,
  `FluidAmountDisplaySource`, `FluidListDisplaySource`, `PackageAddressDisplaySource`,
  `ValueListDisplaySource`, `ElevatorContactBlockEntity` (floor reporting),
  `ContentObserverBlockEntity`/`ThresholdSwitchBlockEntity` (`notifyGatherers`),
  `BeltTunnelBlockEntity` (item counting for gatherers); spread over `src/displaylink.rs`,
  `src/detector.rs`, `src/elevator.rs`, `src/tunnel.rs`, `src/factory.rs`, `src/factory_ui.rs`.

* `src/steam.rs`, `src/fluids.rs`, `src/lib.rs`, `src/createui.rs`, `src/displaylink.rs`, `tools/gen_tank_models.py` — Create 6.0.10 (MIT), BoilerData (включая BoilerFluidHandler), BoilerHeater, BoilerHeaters, FluidTankBlock, FluidTankBlockEntity, FluidTankRenderer.renderAsBoiler, BoilerDisplaySource, BlockHelper.isNotUnheated, AllBlocks, AllPartialModels. Модели закрытых стенок бака генерируются собственной геометрией, текстуры, манометр и стрелка загружаются из jar. Набор спрайтов `assets/create/particles/steam_jet.json` — собственный файл со ссылками на текстуры jar.

* `src/pipes.rs`, `src/fluids.rs`, `src/mech.rs`, `src/hatch.rs`, `src/createui.rs`, `tools/gen_pipe_states.py` — Create 6.0.10 (MIT), GlassFluidPipeBlock, AxisPipeBlock, StraightPipeBlockEntity, StraightPipeFluidTransportBehaviour, TransparentStraightPipeRenderer, EncasedPipeBlock, FluidPipeBlock (onWrenched, tryEncase, updateBlockState), FluidTransportBehaviour.getRenderedRimAttachment, StandardPipeFluidTransportBehaviour, PipeAttachmentModel, SmartFluidPipeBlock, SmartFluidPipeBlockEntity (SmartPipeBehaviour, SmartPipeFilterSlot), FilteringBehaviour.forFluids, AllShapes.
* `src/valve.rs`, `src/kinetics.rs`, `src/create.rs`, `src/machines.rs`, `src/createui.rs`, `src/clicks.rs` — Create 6.0.10 (MIT), FluidValveBlock, FluidValveBlockEntity, FluidValveRenderer, ValvePipeBehaviour, ValveHandleBlock, ValveHandleBlockEntity, ValveHandleScrollValueBehaviour, ValveHandleValueBox, HandCrankBlockEntity.getIndependentAngle, DirectionalAxisKineticBlock.getStateForPlacement, AllShapes.
* `src/fluids.rs`, `tools/gen_creative_tank.py` — Create 6.0.10 (MIT), FluidTankBlock.creative, CreativeFluidTankBlockEntity, CreativeSmartFluidTank, FluidTankGenerator("creative_"). Модели творческого бака — собственные json-наследники моделей бака со ссылками на текстуры jar.
* `src/pfi.rs` — Create 6.0.10 (MIT), PortableStorageInterfaceBlock.forFluids, PortableFluidInterfaceBlockEntity, PortableStorageInterfaceRenderer.
* `tools/gen_fluid_blocks.py` — Create 6.0.10 (MIT), AllShapes (SMART_FLUID_PIPE_*, FLUID_VALVE, VALVE_HANDLE), свойства блоков из AllBlocks.
* `src/hose.rs`, `src/create.rs`, `src/kinetics.rs`, `src/mech.rs`, `src/createui.rs`, `src/fluids.rs`, `src/fx.rs`, `tools/gen_fluid_blocks.py` — Create 6.0.10 (MIT), HosePulleyBlock, HosePulleyBlockEntity, HosePulleyFluidHandler, FluidManipulationBehaviour, FluidDrainingBehaviour, FluidFillingBehaviour, FluidFX.splash, HosePulleyRenderer, AbstractPulleyRenderer.
* `src/arm.rs`, `src/burner.rs` — Create 6.0.10 (MIT), AllArmInteractionPointTypes.BlazeBurnerType, BlazeBurnerPoint, BlazeBurnerBlock.tryInsert, BlazeBurnerBlockEntity.tryUpdateFuel.
* `src/whistle.rs`, `src/clicks.rs`, `src/mech.rs`, `src/createui.rs`, `src/create.rs`, `src/lib.rs`, `src/kinetics.rs`, `src/filterdata.rs`, `tools/gen_whistle.py` — Create 6.0.10 (MIT), WhistleBlock, WhistleExtenderBlock, WhistleBlockEntity, WhistleRenderer, WhistleSoundInstance, WhistleGenerator, IWrenchable, FluidTankBlock, BoilerData, SteamJetParticleData, AllShapes, AllBlocks, AllBlockEntityTypes, AllPartialModels, AllSoundEvents, AllCreativeModeTabs, SharedProperties. Модели и звуки загружаются из jar.
* `src/steam.rs`, `src/fluids.rs`, `src/engine.rs` — Create 6.0.10 (MIT), BoilerData.evaluate, BoilerData.tick, BoilerData.addToGoggleTooltip, FluidTankBlockEntity.getControllerBE, CreativeFluidTankBlockEntity, WhistleBlock.getAttachedDirection, WhistleBlockEntity.tick, SteamJetParticleData.
* `src/burner.rs`, `src/lib.rs` — Create 6.0.10 (MIT), BlazeBurnerHandler.onThrowableImpact, thrownEggsGetEatenByBurner, splashExtinguishesBurner, AllSoundEvents.BLAZE_MUNCH.

* Последовательная коробка передач — Create 6.0.10 (MIT). В `src/sequencer.rs` перенесены
  `SequencedGearshiftBlock`, `SequencedGearshiftBlockEntity` с `SequenceContext`, `Instruction`,
  `InstructionSpeedModifiers`, `SequencerInstructions`, `OnIsPoweredResult`,
  `ConfigureSequencedGearshiftPacket`, методы `KineticBlockEntity`, `IWrenchable`,
  `LinearActuatorBlockEntity`, `GantryCarriageBlockEntity` и `MechanicalBearingBlockEntity`.
  В `src/kinetics.rs`, `src/create.rs`, `src/mech.rs`, `src/clicks.rs` — подключение
  `SequencedGearshiftBlock`, `SequencedGearshiftBlockEntity`, `RotatedPillarKineticBlock`,
  `HorizontalAxisKineticBlock`, `KineticBlockEntity.copySequenceContextFrom`, `IWrenchable`,
  `SplitShaftBlockEntity`, `SplitShaftRenderer`, `SplitShaftVisual`. В `src/bearing.rs` и
  `src/hose.rs` — ограничение хода из `MechanicalBearingBlockEntity`, `LinearActuatorBlockEntity`,
  `GantryCarriageBlockEntity`. В `src/sequencer_ui.rs`, `src/lib.rs`, `src/createui.rs` и
  `src/create.rs` — `SequencedGearshiftScreen`, `SequencerInstructions`, `InstructionSpeedModifiers`,
  `ScrollInput`, `SelectionScrollInput`, `IconButton`, `AllIcons`, `AllGuiTextures`,
  `ConfigureSequencedGearshiftPacket`. Свойства блока по `AllBlocks`,
  `SequencedGearshiftGenerator` и `AllBlockEntityTypes`. Модели и текстуры остаются в jar.
* `src/createui.rs` — Create 6.0.10 (MIT), GoggleOverlayRenderer, RemovedGuiUtils.drawHoveringText (границы подсказки очков).

* Create (MIT), `GantryCarriageRenderer.renderSafe`: поворот шестерён каретки в
  `src/kinetics.rs` (`gantry_wheels_orient`). `GantryContraptionEntity.checkPinionShaft` и
  `KineticBlockEntity.onSpeedChanged` → `assembleNextTick` использованы как образец для сборки
  механизма у крутящегося вала в `src/bearing.rs` (`placed`).

* Create (MIT), блок-липучка: `StickerBlock`, `StickerBlockEntity`, `StickerRenderer`,
  `SuperGlueItem.spawnParticles`, `SuperGlueEntity.isValidFace`, `AllSoundEvents.SLIME_ADDED`,
  `Contraption.moveBlock` и `BlockMovementChecksImpl` (ветки липучки) — в `src/sticker.rs` и
  `src/contraption.rs`.

* Материалы и еда — Create 6.0.10 (MIT). `tools/gen_materials.py` использует данные регистрации
  `AllItems`, параметры `BuildersTeaItem`, порядок и видимость из `AllCreativeModeTabs` и
  состав тегов из `AllTags` и `CreateRegistrateTags`. Файлы `assets/create/items` содержат
  только ссылки на модели jar. `src/materials.rs` переносит `ExperienceNuggetItem`,
  `SequencedAssemblyItem`, компонент `AllDataComponents.SEQUENCED_ASSEMBLY` и условие
  `TagDependentIngredientItem.shouldHide` для дроблёных руд других модов.

* Create 6.0.10 (MIT), панель управления постройкой в `src/controls.rs`, `src/kinetics.rs`,
  `src/createui.rs` и `src/elevator.rs`: ContraptionControlsBlock, ControlsBlock,
  ContraptionControlsBlockEntity, ContraptionControlsMovement, ContraptionControlsMovingInteraction,
  ContraptionDisableActorPacket, ContraptionControlsRenderer, Contraption, MovementBehaviour,
  FilteringBehaviour, AllItemTags, AllShapes, AllPartialModels, ElevatorControlsHandler,
  ElevatorTargetFloorPacket и ElevatorContactBlock.callToContactAndUpdate.

* Механический каток Create 6.0.10 (MIT). В `src/roller.rs` перенесены `RollerBlock`,
  `RollerBlockItem`, `RollerBlockEntity`, `RollerMovementBehaviour` для построек без поездов,
  `RollerRenderer`, `PoleHelper`, `FilteringBehaviour`, `ValueSettingsBehaviour`,
  `ValueSettingsScreen`, `AllGuiTextures`, `AllIcons`, `AllSoundEvents`, `CKinetics`, `CEquipment`.
  В `src/actors.rs` и `src/kinetics.rs` — `RollerMovementBehaviour`, `BlockBreakingMovementBehaviour`,
  `HarvesterActorVisual`, `RollerActorVisual`, `AllPartialModels`. В `src/create.rs`, `src/createui.rs`,
  `src/mech.rs`, `src/clicks.rs`, `src/contraption.rs` — `RollerBlock`, `RollerBlockItem`,
  `AttachedActorBlock`, `RollerBlockEntity.RollerValueBox`, `ScrollOptionBehaviour`,
  `ValueSettingsScreen`, `BlockMovementChecksImpl`. Свойства блока, вкладка, теги, дроп и урон
  по `AllBlocks`, `SharedProperties`, `AllCreativeModeTabs`, `CreateDamageSources` и
  `AllDamageTypes`. Модели и текстуры загружаются из jar Create.

* Create 6.0.10 (MIT), механический сборщик в `src/crafter.rs`. Перенесены
  `MechanicalCrafterBlock`, `MechanicalCrafterBlockEntity`, `MechanicalCrafterRenderer`,
  `RecipeGridHandler`, `MechanicalCraftingInput`, `CrafterHelper`, `ConnectedInputHandler`,
  `EdgeInteractionBehaviour`, `EdgeInteractionHandler`, `EdgeInteractionRenderer`,
  `AllSoundEvents`, `AllRecipeTypes`, `CRecipes`. Порядок и углы направлений по
  `net.createmod.catnip.math.Pointing` (Ponder / catnip, MIT).
  В `src/create.rs`, `src/kinetics.rs`, `src/lib.rs`, `src/mech.rs`, `src/clicks.rs` и
  `src/createui.rs` использованы `MechanicalCrafterBlock`, `MechanicalCrafterRenderer`,
  `ICogWheel`, `EdgeInteractionRenderer`. В `src/arm.rs` использованы
  `AllArmInteractionPointTypes.CrafterType`, `CrafterPoint`, `ArmAngleTarget`.
  Свойства блока, предмета и модели по `AllBlocks`, `SharedProperties`, `AllItems` и
  `AllPartialModels`. Ассеты загружаются из jar Create.

* `src/cart.rs` — CartAssemblerBlock, CartAssemblerBlockEntity, CartAssemblerBlockItem,
  CartAssembleRailType, ControllerRailBlock, MountedContraption, MinecartContraptionItem,
  OrientedContraptionEntity и MinecartSim2020. `src/mech.rs` — CartAssemblerBlock.onWrenched
  и onSneakWrenched (Create 6.0.10, MIT, ac0c444d9828da3453ae8cc65338e8de063286fb).

* Create 6.0.10 (MIT) — `ElevatorContraption.syncControlDisplays` в `src/controls.rs`,
  `MinecartContraptionItem.wrenchCanBeUsedToPickUpMinecartContraptions` в `src/lib.rs`.
* `src/cart.rs` — Contraption.expandBoundsAroundAxis и getRadius.
* `src/lib.rs` (`assemble_as`, `settle_body`), `src/plotsrv.rs`, `src/bearing.rs`, `src/cart.rs`,
  `src/railway/train/assemble.rs` — порядок хрупких блоков из Contraption.removeBlocksFromWorld
  и addBlocksToWorld.
  `src/actors.rs`, `src/deployer.rs`, `src/transport.rs` — OrientedContraptionEntity.tickContraption
  в режиме ROTATE_PAUSED (Create 6.0.10, MIT).

* Create 6.0.10 (MIT), наждачная бумага: `SandPaperItem`, `SandPaperItemComponent`,
  `SandPaperItemRenderer`, `SandPaperPolishingRecipe`, звуки `SANDING_SHORT`/`SANDING_LONG` из
  `AllSoundEvents` — в `src/sandpaper.rs`; данные рецепта `sandpaper_polishing/rose_quartz` — в
  `src/procrecipes.rs`; `DeployerApplicationRecipe.convert` (полировка активатором) — в
  `src/deployer.rs`. Ассеты загружаются из jar Create.

* Create 6.0.10 (MIT), длиннохват: `ExtendoGripItem`, `ExtendoGripItemRenderer`,
  `ExtendoGripRenderHandler` — в `src/extendo.rs`; `BacktankUtil` (расход воздуха, полоса
  инструмента, предупреждения) — в `src/backtank.rs`. Ассеты загружаются из jar Create.

* Create 6.0.10 (MIT), картофельная пушка: `PotatoCannonItem`, `PotatoCannonItemRenderer`,
  `PotatoCannonRenderHandler`, `PotatoCannonPacket`, `ShootableGadgetItemMethods`,
  `ShootableGadgetRenderHandler`, `ShootGadgetPacket`, `PotatoProjectileEntity`,
  `PotatoProjectileRenderer`, `PotatoCannonProjectileType`, `AllPotatoProjectileTypes`,
  `AllPotatoProjectileRenderModes`, `AllPotatoProjectileEntityHitActions`,
  `AllPotatoProjectileBlockHitActions`, `AirParticle`, `CEquipment.maxPotatoCannonShots` — в
  `src/potato.rs`; данные `damage_type/potato_cannon`, `enchantment/potato_recovery` и теги чар —
  в `data/`. Ассеты загружаются из jar Create.
* Create 6.0.10 (MIT): `BacktankBlock`, `BacktankBlockEntity`, `BacktankRenderer`, `BacktankItem`,
  `BacktankBlockItem`, `AllArmorMaterials`, `BuilderTransformers.backtank`, `AllShapes.BACKTANK`,
  `AllEnchantments` (capacity) — в `src/backtank.rs` и `tools/gen_diving.py`;
  `DivingHelmetItem`, `DivingBootsItem`, `HeavyBootsOnPlayerMixin`, `LavaSwimmingMixin`,
  `NetheriteDivingHandler`, `RemainingAirOverlay`, `ClientEvents.getFogDensity`,
  `BaseArmorItem`, `LayeredArmorItem`, `BacktankArmorLayer`,
  `NetheriteBacktankFirstPersonRenderer` — в
  `src/diving.rs`, `src/mixins/carry.rs`, `src/mixins/after_move.rs`. Ассеты загружаются из jar Create.

**Machine processing of Create materials (1.21.1, 6.0.10-280, MIT).** Recipe parameters
from CreateCrushingRecipeGen, CreateMillingRecipeGen and CreateWashingRecipeGen are read
from the generated recipe data, not assets, by `tools/gen_material_processing.py` into
`src/material_recipes.rs`. CreateMixingRecipeGen, CreateCompactingRecipeGen,
CreatePressingRecipeGen, CreateCuttingRecipeGen and CreateFillingRecipeGen supply the
material entries in `src/procrecipes.rs`, `src/machines.rs`, `src/sawing.rs` and
`src/fluids.rs`. AllFanProcessingTypes.SplashingType, RecipeApplier.applyRecipeOn,
FanProcessing and ProcessingOutput inform `src/mech.rs` and `src/processing.rs`.
SpoutBlockEntity.onItemReceived / whenItemHeld and FillingBySpout inform the depot and
belt paths in `src/fluids.rs` and `src/machines.rs`. CreateSequencedAssemblyRecipeGen,
SequencedAssemblyRecipe and its serializer supply the step matching, progress component,
tooltip, loops and weighted results in `src/material_assembly.rs`, used by
`src/materials.rs`, `src/deployer.rs`, `src/machines.rs` and `src/fluids.rs`.
`src/material_washing.rs`, `src/mech.rs`, `src/beltinv.rs` and `src/logistics.rs` also
adapt AirCurrent.findAffectedHandlers/tickAffectedHandlers, FanProcessing.applyProcessing,
TransportedItemStack serialization, BeltInventory.applyToEachWithin and
DepotBehaviour.applyToAllItems (washing transported material stacks).

* Create 6.0.10-280 (MIT), `SlidingDoorBlock`, `SlidingDoorBlockEntity`,
  `SlidingDoorRenderer`, `SlidingDoorShapes`, `BuilderTransformers.slidingDoor`,
  `AllBlocks`, `AllPartialModels.FOLDING_DOORS`, `IWrenchable`, `AllCreativeModeTabs`
  → `src/sliding_doors.rs`, регистрация и вызовы в `lib.rs`, `create.rs`, `kinetics.rs`,
  `clicks.rs`, `mech.rs`, `filterdata.rs` и декларации/теги/ссылки на модели
  `tools/gen_sliding_doors.py`. Модели дверей загружаются из внешнего jar.

* Проверка механизмов по Create 6.0.10-280 (MIT): `StickerBlock.getStateForPlacement`,
  `neighborChanged`, `shouldCheckWeakPower`, `Contraption.moveBlock` и
  `SuperGlueEntity.isValidFace` → `src/sticker.rs`, `src/contraption.rs` и очистка
  в `src/lib.rs`. `RollerMovementBehaviour.visitNewPosition/tryFill/onBlockBroken` и
  `BlockBreakingMovementBehaviour.tickBreaker` → `src/roller.rs`, `src/actors.rs`;
  модификатор дальности `PoleHelper.getOffset` и `ExtendoGripItem` →
  `src/extendo.rs`, `src/roller.rs`, `src/createui.rs`.
  `ContraptionControlsMovement.isSameFilter`, `ContraptionControlsBlockEntity.sendStatus`
  и `AllItemTags.CONTRAPTION_CONTROLLED` → `src/controls.rs`, `src/filters.rs`,
  `data/create/tags/item/contraption_controlled.json`.

* Create 6.0.10-280 (MIT): `AllItems`, `AllArmorMaterials`, `CardboardArmorItem`,
  `BaseArmorItem` → `tools/gen_cardboard.py`, cardboard item declarations and inventory
  models (references only); `CardboardArmorHandler`, `CardboardArmorHandlerClient`,
  `CardboardArmorStealthOverlay`, `PackageRenderer.renderBox`, `PackageStyles` and
  `TickBasedCache` → `src/cardboard.rs`, shared equipment synchronization/rendering in
  `src/diving.rs`, hooks in `src/lib.rs`. Models and textures come from the user's Create jar.
* Create 6.0.10-280 (MIT): WorldshaperItem, ZapperItem, ZapperInteractionHandler, TerrainBrushes,
  TerrainTools, PlacementOptions, PlacementPatterns, Brush, ShapedBrush, CuboidBrush, SphereBrush,
  CylinderBrush, DynamicBrush and FlattenTool → src/worldshaper.rs; WorldshaperScreen, ZapperScreen,
  ConfigureWorldshaperPacket, AllGuiTextures, AllIcons and ScrollInput → src/worldshaper_ui.rs;
  registration/UI hooks in src/create.rs, lib.rs, createui.rs and clicks.rs. Item models and GUI
  textures referenced from the Create jar; no textures copied.

### Create 6.0.10 — building palette (MIT)

`tools/gen_decor.py` and generated native declarations, loot and membership
data: Create tag `mc1.21.1-6.0.10`, AllBlocks, AllPaletteBlocks, AllPaletteStoneTypes,
PaletteBlockPattern, PalettesVariantEntry, PaletteBlockPartial, WindowGen, MetalBarsGen,
CreateRegistrate, BuilderTransformers, SharedProperties, CopperBlockSet and
AllCreativeModeTabs. `src/decor.rs`, its click predicates and wrench registration:
LayeredBlock, ConnectedPillarBlock, MetalLadderBlock and its PlacementHelper,
CardboardBlock, TrainTrapdoorBlock, CasingBlock and CEquipment. Render resources,
including models and textures, are referenced in the user's Create jar and are
not redistributed. No crafting, world generation or processing recipes added.

* Create 6.0.10-280 (MIT): ClipboardBlock, ClipboardBlockItem, ClipboardBlockEntity, ClipboardEntry,
  ClipboardContent, ClipboardEditPacket, ClipboardOverrides, ClipboardScreen, AllShapes.CLIPBOARD_*,
  AllGuiTextures, AllIcons → src/clipboard.rs, src/clipboard_ui.rs, block declaration and native
  item model references; hooks in src/{clicks,create,createui,lib}.rs. WorldshaperRenderHandler
  → preview and exposed-edge mesh in src/worldshaper.rs. Jar artwork referenced, not copied.

* Create 6.0.10-280 (MIT): `TrackBlock`, `TrackShape`, `TrackBlockItem`,
  `TrackPlacement`, `TrackVoxelShapes`, `AllShapes`, `TrackPaver`, `ITrackBlock`,
  `TrackNodeLocation`, `BezierConnection` (Runtime, SegmentAngles), `TrackRenderer`,
  `TrackBlockEntity`, `AllPartialModels`, `AllBlocks` → `src/railway/{mod,geometry,graph,paving}.rs`,
  `tools/gen_track.py`, соответствующие декларации, теги и регистрация в
  `lib.rs`, `create.rs`, `kinetics.rs`, `clicks.rs`, `mech.rs`, `filterdata.rs`.
  Исходные модели шпал, рельсов и прямых участков берутся из подключённого jar.
* Create (MIT), `TrackPlacement.clientTick/line` и `PlaceExtendedCurvePacket` →
  `src/railway/preview.rs`, `src/railway/mod.rs`, `src/createui.rs`, `src/create.rs`, `src/lib.rs`.


Wooden/metal brackets: `src/brackets.rs` and hooks in `create.rs`, `mech.rs`,
`clicks.rs`, `pipes.rs`, `gen_decor.py`: Create's BracketBlock, BracketBlockItem,
BracketedBlockEntityBehaviour, BracketedKineticBlockModel, PipeAttachmentModel,
IWrenchableWithBracket and AllBlocks (same MIT release). The jar supplies
the directional models, not a copy of their geometry or textures.

* Create 6.0.10 (MIT), TrackPropagator.isValidGraphNodeLocation, TrackGraph,
  TrackNodeLocation, GlobalRailwayManager → src/railway/network.rs, подключение
  к жизненному циклу мира, изменению блока и командной диагностике в src/lib.rs.

* Create 6.0.10-280 (MIT): AllBlocks.TOOLBOXES, AllShapes.TOOLBOX, ItemSlots,
  ToolboxBlock, ToolboxBlockEntity, ToolboxInventory, ToolboxMenu/ToolboxSlot,
  ToolboxScreen, ToolboxRenderer, ToolboxDisposeAllPacket, ItemHelper.calcRedstoneFromInventory,
  UncontainableBlockItem -> src/toolbox.rs and tools/gen_toolboxes.py. Native block/item/menu
  definitions use the original jar resources by reference; no jar textures or models copied.

* Copycat panels and steps, Create 6.0.10 (MIT), in `src/copycats.rs`:
  `CopycatBlock`, `WaterloggedCopycatBlock`, `CopycatBlockEntity`,
  `CopycatPanelBlock`, `CopycatStepBlock`, `CopycatPanelModel`, `CopycatStepModel`,
  `BakedModelHelper.cropAndMove`, `PoleHelper`, and `IWrenchable` (material
  interaction, waterlogged placements and transforms, UV crops, material and
  consumed-stack lifecycle). `tools/gen_copycats.py` references `AllBlocks`,
  `AllShapes`, `AllTags`, `SharedProperties` and `BuilderTransformers.copycat`.
  Only model identifiers reference the original assets, which stay in the Create JAR.

* Create 6.0.10-280 (MIT): TrackTargetingBlockItem, TrackTargetingBehaviour,
  TrackGraphHelper.getGraphLocationAt, StationBlock, StationBlockEntity
  (tryEnterAssemblyMode, refreshAssemblyInfo, trackClicked, isValidBogeyOffset),
  GlobalStation, StationRenderer, StationScreen, AbstractStationScreen,
  AssemblyScreen, StationEditPacket, Abstract/StandardBogeyBlock,
  BogeyBlockEntityRenderer, StandardBogeyRenderer, BuilderTransformers.bogey,
  AllShapes.STATION и AllBlocks → src/railway/station.rs, station/ui.rs,
  railway/network.rs, tools/gen_station.py и их регистрация. Текстуры, модели
  и экранные атласы используются непосредственно из внешнего пакета Create.

* Create 6.0.10-280 (MIT): ClipboardValueSettingsHandler, LinkBehaviour.readFromClipboard and
  writeToClipboard, ClipboardBlock.canSurvive -> src/clipboard.rs and src/redlink.rs.
* Create 6.0.10-280 (MIT), TrackEdge, BezierConnection.Runtime,
  TravellingPoint, Navigation → src/railway/travel.rs; графовые экспорты в
  railway/network.rs. Активы не включены.


* Create 6.0.10 (MIT) metal girders: `src/girders.rs` uses `GirderBlock`,
  `GirderEncasedShaftBlock`, `GirderPlacementHelper`, `GirderWrenchBehavior`,
  `ConnectedGirderModel`, `ShaftBlock.useItemOn` and `AllShapes`. The rotating
  shaft delegates to the established kinetic renderer and solver.
  `tools/gen_girders.py` uses Create registration and shape facts, with references
  to the pinned jar's original assets; no assets reproduced.



* Create 6.0.10 (MIT), пояс ящиков: ToolboxHandler, ToolboxEquipPacket,
  ToolboxDisposeAllPacket, ToolboxBlockEntity.tickPlayers/unequip/tickAudio,
  ToolboxInventory.takeFromCompartment/distributeToCompartment, ItemReturnInvWrapper
  — `src/toolbelt.rs`, `src/toolbox.rs`.
  ToolboxHandlerClient, RadialToolboxMenu, AllKeys.TOOLBELT, AllGuiTextures,
  AllIcons — `src/toolbelt_ui.rs`; изображения берутся из jar.

* Create 6.0.10 (MIT) rose quartz lamp in `src/rose_lamp.rs` and
  `tools/gen_rose_lamp.py`: `RoseQuartzLampBlock` and
  `AllBlocks.ROSE_QUARTZ_LAMP` (cluster, signal, timings and wrench).


* Create 6.0.10-280 (MIT): CreatePaths, CSchematics, ClientSchematicLoader,
  ServerSchematicLoader, SchematicExport and SchematicUploadPacket → src/schematic_io.rs
  and src/schematics.rs; SchematicTableBlock/BlockEntity/Menu/Screen, SchematicItem,
  SchematicSyncPacket, SchematicPlacePacket, SchematicAndQuillHandler, SchematicPromptScreen,
  SchematicEditScreen, PlacementToolBase, ToolSelectionScreen and ToolType → src/schematics.rs
  and src/schematic_ui.rs; SchematicannonBlock/BlockEntity/Menu/Inventory/Screen/Renderer,
  LaunchedItem, ItemRequirement, ConfigureSchematicannonPacket → src/schematicannon.rs
  and src/schematic_ui.rs. AllBlocks, AllItems, AllShapes → tools/gen_schematics.py.
  Models, GUI artwork and sounds are referenced from the Create jar, not copied.

* Create 6.0.10 (MIT) mysterious clock in `src/mysterious_clock.rs`,
  `src/create.rs` and `tools/gen_mysterious_clock.py`: `CuckooClockBlock`,
  `CuckooClockBlockEntity`, `CuckooClockRenderer`, `CreateDamageSources`,
  `BuilderTransformers.cuckooClock` and `AllShapes.CUCKOO_CLOCK`.

* Create 6.0.10-280 (MIT): Train, Carriage, CarriageBogey, CarriageContraption,
  CarriageContraptionEntity, StationBlockEntity.assemble/tryDisassembleTrain,
  ControlsBlock, ControlsInteractionBehaviour, ControlsHandler,
  ControlsInputPacket, AllShapes.CONTROLS -> src/railway/train.rs,
  railway/train/{assemble,persist,controls}.rs, station и инструменты
  tools/gen_train_controls.py. Модель пульта берётся непосредственно из jar.


* Create 6.0.10 (MIT), настоящие пищевые жидкости и цинк: `AllFluids`,
  `VirtualFluid`, `FluidHelper` — `src/material_fluids.rs`, `src/fluids.rs`
  и `src/pipes.rs`; `CreateMixingRecipeGen`, `CreateCompactingRecipeGen`,
  `CreateFillingRecipeGen`, `CreateEmptyingRecipeGen`, `GenericItemEmptying`
  — порции и требования в `src/procrecipes.rs`, `src/processing.rs`,
  `src/fluids.rs`; `AllConfiguredFeatures`, `AllPlacedFeatures`,
  `AllBiomeModifiers` — данные жилы цинка в `tools/gen_material_fluids.py`.
  Оригинальные спрайты и модели загружаются из jar.


* Железнодорожные устройства Create 6.0.10-280 (MIT): в `src/railway/operations/mod.rs`
  перенесены `TrackTargetingBlockItem`/`TrackTargetingBehaviour`, `SignalBlock`,
  `SignalBlockEntity`/`SignalVisual`/`SignalRenderer`, `TrackObserverBlock`,
  `TrackObserverBlockEntity`/`TrackObserverRenderer` и `Train.tickTrackObserver`.
  В `operations/sections.rs` использованы `SignalBoundary`, `SignalEdgeGroup`,
  `SignalPropagator` и логика пересечения точек из `Train`. В `operations/schedule.rs`
  использованы `ScheduleItem`, `ScheduleEntry`, `ScheduleRuntime`, `DestinationInstruction`,
  `ChangeTitleInstruction`, `ChangeThrottleInstruction`, `ScheduledDelay`,
  `TimeOfDayCondition`, `PlayerPassengerCondition`, `StationPoweredCondition` и
  `StationUnloadedCondition`; в `operations/schedule/ui.rs` — `ScheduleScreen`,
  `AllGuiTextures`, `AllIcons`, `SelectionScrollInput`. Модели, звуки и GUI-текстуры
  не копируются; новые JSON ссылаются на ресурсы jar.

* Create 6.0.10 (MIT) bells in `src/create_bells.rs`, `tools/gen_bells.py`:
  `AbstractBellBlock`, `AbstractBellBlockEntity`, `PeculiarBellBlock`,
  `HauntedBellBlock`, `HauntedBellBlockEntity`, `BellRenderer`,
  `HauntedBellPulser`, `SoulPulseEffect`, `SoulPulseEffectHandler`,
  `SoulParticle`, `BuilderTransformers.bell`, `AllShapes`.

* Create 6.0.10-280 (MIT): SlidingDoorMovementBehaviour, DoorMovingInteraction,
  SlidingDoorRenderer, DoorControlBehaviour, DoorControl, StandardBogeyRenderer,
  CarriageBogey.updateAngles -> railway/train/{doors,visual}.rs, station/ui.rs,
  src/sliding_doors.rs и tools/gen_train_visuals.py. Внешний jar остаётся
  единственным источником моделей; в моде наследники со способом cutout.

* Create 6.0.10-280 (MIT): AllKeys, PlacementToolBase, SchematicTransformation,
  and SchematicAndQuillHandler.mouseScrolled -> src/schematic_ui.rs.

* Create 6.0.10 (MIT): panel special cases in `src/copycats.rs` and
  `tools/gen_copycat_special.py`: `CopycatPanelBlock.prepareMaterial`,
  `CopycatSpecialCases`, `CopycatBarsModel` and
  `SpecialCopycatPanelBlockState`. Model references point into jar.

* Create 6.0.10-280 (MIT): CarriageContraption conductor seats,
  CarriageContraptionEntity.checkConductors, SeatInteractionBehaviour,
  ConductorBlockInteractionBehavior, MountedStorageManager.canUseForFuel,
  Train.burnFuel/maxSpeed/maxTurnSpeed -> railway/train/{riders,assemble,persist}.rs,
  train.rs, seat.rs. Без копирования моделей/звуков.


* Железнодорожные устройства, дополнение Create 6.0.10-280 (MIT):
  `CargoThresholdCondition`, `ItemThresholdCondition`, `FluidThresholdCondition`,
  `RedstoneLinkCondition`, `IdleCargoCondition` и `ScheduleMenu` →
  `src/railway/operations/schedule.rs`, `schedule/ui.rs`, `src/redlink.rs`;
  `ObservedTrainNameSource` → `src/railway/operations/mod.rs`, `src/displaylink.rs`;
  `StationBlockEntity.applyAutoSchedule`, `DepotBehaviour` → `schedule.rs`,
  `src/railway/station.rs`, `src/tunnel.rs`, `src/clicks.rs`.

* Create 6.0.10 (MIT) ordinary pipe bracket extension in `src/brackets.rs`,
  `src/pipes.rs` and `src/fluids.rs`: `FluidPipeBlock.updateBlockState`,
  `canConnectTo`, `onRemove`, `FluidPropagator.getStraightPipeAxis`,
  `BracketedBlockEntityBehaviour` and `BracketBlock.getSuitableBracket`.


* Create 6.0.10-280 (MIT): `AllBlocks.EXPERIENCE_BLOCK`, `SharedProperties.softMetal`,
  `ExperienceBlock.animateTick` and the original experience-block loot/tags in
  `src/material_experience.rs` and the corresponding native declaration/data.
  Experience-block model, texture and animation are loaded from the original jar.

* Create 6.0.10-280 (MIT): `ChromaticCompoundItem`, `ChromaticCompoundColor`,
  `RefinedRadianceItem`, `ShadowSteelItem`, `NoGravMagicalDohickyItem`,
  `CRecipes`, `AllCreativeModeTabs` and `AllDataComponents` in
  `src/material_legacy.rs` and the item declarations. Item art remains in the Create jar.

* Create 6.0.10-280 (MIT): BlueprintItem, BlueprintEntity, BlueprintMenu, BlueprintScreen,
  BlueprintRenderer and BlueprintOverlayRenderer -> src/blueprint.rs. Original jar artwork
  is referenced; no copying of models, sounds or textures.


* Create 6.0.10-280 (MIT): original ordinary recipes and their recipe-book unlocks
  in `data/create/recipe` and `data/create/advancement/recipes`, converted by
  `tools/gen_create_recipes.py`; Create item tag data remains under `data/create/tags/item`.
  The standard common item tag memberships in `data/c/tags/item` were checked against
  the factual compatibility definitions shipped in NeoForge 21.1.228.

## Create: достижения

Данные прогрессии `data/create/advancement/*.json` воспроизводят определения
`AllAdvancements`, `CreateAdvancement` и `SimpleCreateTrigger` (Create 6.0.10,
MIT, `ac0c444d9828da3453ae8cc65338e8de063286fb`). Экраны используют оригинальные
ключи локализации и фоновую текстуру непосредственно из Create JAR.

* `src/cardboard_sword.rs`, `data/create/horizon/item/cardboard_sword.json` и ссылки модели: игровые свойства и отмена урона с отбрасыванием из Create 6.0.10 `CardboardSwordItem`, `CardboardSwordItemRenderer`, `AllItems`, `AllToolMaterials`, `AllSoundEvents` (MIT); модели и звук читаются из исходного jar.

* Create 6.0.10-280 (MIT), stage II recipes: `CreatePressingRecipeGen`,
  `CreateHauntingRecipeGen`, `AllFanProcessingTypes.HauntingType`,
  `FanProcessing.applyProcessing` and `RecipeApplier.applyRecipeOn`.
  The original recipe data comes through `tools/gen_create_processing.py`; its
  consumers are `processing.rs`, `machines.rs`, `mech.rs`, `material_washing.rs`,
  and `filters.rs`. Art remains in the original jar.

* Create 6.0.10-280 (MIT), stage III recipes: original milling, crushing, splashing,
  mixing, compacting, deploying, item application, cutting and sandpaper polishing
  data, converted in `tools/gen_create_processing.py` and consumed in `processing.rs`,
  `deployer.rs`, `sawing.rs` and `sandpaper.rs`. Ars Elemental's mandatory Ars Nouveau
  relationship was verified in the upstream 1.21 mod metadata; no code reused.

* `src/railway/train/crash.rs`, `src/railway/train/relocate.rs` — Train.collideWithOtherTrains, Train.findCollidingTrain, Train.crash, TrainRelocator, TrainRelocationPacket (Create 6.0.10, MIT). The non-destructive crash blast is Horizon's own vanilla explosion.

* `src/tree_fertilizer.rs`, `src/mixins/tree_dream.rs`, `src/mixins/tree_fertilizer.rs`, декларация предмета: `TreeFertilizerItem`, внутренний `TreesDreamWorld` и `AllItems` из Create 6.0.10 (MIT). Генераторы деревьев, состояния ванили и частицы даёт Horizon; ссылки на модель идут в jar, ассеты не копировались.

* Create 6.0.10-280 (MIT), stage IV: `PotionFluid`, `PotionFluidHandler`,
  `GenericItemFilling`, `GenericItemEmptying`, `FilterItemStack`,
  `CreateFillingRecipeGen` and `CreateEmptyingRecipeGen` for
  `src/material_potions.rs`, `src/fluids.rs`, `src/pipes.rs`, `src/filters.rs`
  and the corresponding original recipe data. Fluid textures remain in the original jar.

* Create 6.0.10-280 (MIT): `MechanicalCraftingRecipe`, `MechanicalCraftingInput`,
  `RecipeGridHandler.tryToApplyRecipe` and the 9×9 limit in `AllRecipeTypes`,
  ported in `src/crafter.rs`. The original mechanical recipe data is converted
  by `tools/gen_create_mechanical.py` with the explicitly excluded wand omitted.

* `src/cart/controller.rs` — ControllerRailBlock and ControllerRailGenerator (Create 6.0.10, MIT); original model textures from the existing Create resource jar, not copied.
{
  "model": {
    "type": "minecraft:model",
    "model": "create:item/controller_rail"
  }
}
{
  "template": "minecraft:rail",
  "properties": {
    "requires_tool": true,
    "occludes": false
  },
  "state_properties": {
    "backwards": {
      "type": "boolean"
    },
    "power": {
      "type": "enum",
      "values": [
        "0",
        "1",
        "2",
        "3",
        "4",
        "5",
        "6",
        "7",
        "8",
        "9",
        "10",
        "11",
        "12",
        "13",
        "14",
        "15"
      ]
    }
  },
  "default_state": {
    "shape": "north_south",
    "backwards": "false",
    "power": "0",
    "waterlogged": "false"
  }
}
{
  "type": "minecraft:block",
  "pools": [
    {
      "rolls": 1,
      "conditions": [
        {
          "type": "minecraft:survives_explosion"
        }
      ],
      "entries": [
        {
          "type": "minecraft:item",
          "name": "create:controller_rail"
        }
      ]
    }
  ]
}

* Create 6.0.10-280 (MIT): original special crafting types
  `ItemCopyingRecipe` and `ToolboxDyeingRecipe`, ported in
  `src/material_special_recipes.rs`, with the original two recipe declarations.
  NeoForge 21.1.228 (LGPL-2.1-only): the common vanilla dye tag membership.

* Create 6.0.10-280 (MIT): original sequenced assembly data for precision
  mechanism, sturdy sheet and track from CreateSequencedAssemblyRecipeGen,
  converted by `tools/gen_create_sequence.py` and consumed by
  `src/material_assembly.rs` (SequencedAssemblyRecipe and serializer).

* `src/cart/coupling.rs` — MinecartCouplingItem, CouplingHandler, MinecartController, CouplingPhysics (Create 6.0.10, MIT), using the engine's native cart velocity and world attachments.

* `src/cart.rs` + body look synchronization in `src/lib.rs` — MountedContraption.capture, customBlockRemoval/Placement and CartAssemblerBlock.MinecartAnchorBlock (Create 6.0.10, MIT). The model remains in the original external jar.

* src/schematic_ui.rs (оформление и подсказки): Create 6.0.10-280
  ToolSelectionScreen, ToolType, IconButton, Indicator, TooltipHelper,
  SchematicannonScreen, SchematicTableScreen, SchematicEditScreen,
  AllGuiTextures, AllIcons (MIT). Все PNG читаются по прежним ссылкам из jar.

* Create 6.0.10-280 (MIT): PotionFluidType's component-based tint contract.
  The generated `src/potion_palette.rs` contains factual effect RGB and
  potion membership/amplifier values from Mojang Minecraft Java Edition
  1.21.1 (official client SHA-1 30c73b1c5da787909b2f73340419fdf13b9def88, locally
  mapped). The class files and mappings are not distributed with the mod.

* `src/cart/visual.rs` — CouplingRenderer.CartEndpoint, CouplingRenderer.renderCoupling and AllPartialModels (Create 6.0.10, MIT). The attachment, ring and connector models and textures are referenced from the existing external Create jar.

* Create 6.0.10-280 (MIT): PotionMixingRecipes' heated, one-bucket conversion
  rule, ported in `src/potion_brewing.rs` using Horizon's live brewing table.
  The Minecraft Java 1.21.1 and Horizon 26.3 default routes were compared
  as factual input/reagent/output triples; no Java classes are distributed.

* `src/railway/train/hud.rs` — Create 6.0.10 (MIT), TrainHUD,
  TrainHUDUpdatePacket and TrainPromptPacket; original GUI widgets read from
  the external Create jar, not included in this distribution.

* `src/railway/train/horn.rs` — Create 6.0.10 (MIT), HonkPacket,
  Train.determineHonk, ArrivalSoundQueue.getFirstWhistle and CarriageSounds.
  Original four sound events are in the external Create jar.

* NeoForge 21.1.228 (LGPL-2.1-only): BlockTagIngredient's projection from a
  loaded block tag through Block.asItem informed the native basin's mud input.
  Uses Horizon registry APIs; does not distribute NeoForge's code or the
  empty-tag display sentinel.

* `src/railway/train/arrival.rs` — Create 6.0.10 (MIT), ArrivalSoundQueue,
  Navigation.startNavigation, CarriageContraption.capture and
  CarriageContraptionEntity.tickArrivalSound. Audio is looked up from the
  original external Create jar and native Minecraft resources.

* `src/railway/train/visual.rs` additionally ports Create 6.0.10 (MIT)
  ControlsMovementBehaviour and ControlsRenderer. Cover and lever are
  referenced from the external Create jar.

* `src/cart/furnace.rs` — Create 6.0.10 (MIT),
  CartAssemblerBlockEntity.assemble/disassembleCart and
  OrientedContraptionEntity.powerFurnaceCartWithFuelFromStorage.

* `src/cart.rs`, `src/transport.rs` — Create 6.0.10 (MIT), mounted
  cart addExtraInventories and PortableItemInterfaceBlockEntity. Reaches
  the native cart inventory through Horizon's entity item capability.

* `src/transport.rs` and `src/railway/train.rs` additionally follow Create
  6.0.10 (MIT) PortableStorageInterfaceMovement, PortableStorageInterfaceBlockEntity
  and AbstractContraptionEntity.shouldActorTrigger for train item transfer.
* `src/pfi.rs` — Create 6.0.10 (MIT), PortableStorageInterfaceBlock.forFluids, PortableStorageInterfaceMovement, PortableStorageInterfaceBlockEntity, PortableFluidInterfaceBlockEntity, PortableStorageInterfaceRenderer, CombinedTankWrapper, FluidTankMountedStorageType, CreativeFluidTankMountedStorageType.

* `src/railway/train/hud.rs` additionally follows the original Create
  6.0.10 (MIT) CarriageContraptionEntity control prompts and Catnip
  PlacementClient bundled in Ponder 1.0.82 (MIT). The direction atlas
  is resolved from the original external Ponder jar.

- Create 6.0.10-280 (MIT), `RadialToolboxMenu.keyPressed`: `src/toolbelt_ui.rs`, `src/mixins/toolbelt_hotbar.rs` (matching the current vanilla hotbar mappings).

* `src/pfi.rs`: уточнён порядок частичного наполнения в `CombinedTankWrapper.fill`, унаследованный `MountedFluidStorageWrapper`, Create 6.0.10-280 (MIT).
* `src/pfi.rs`: разделение таймера удержания и подключения и проверка ближайшей точки актёра — `PortableStorageInterfaceMovement.tick` и `PortableStorageInterfaceBlockEntity.tick/isConnected`, Create 6.0.10-280 (MIT).
* Create 6.0.10-280 (MIT): actual single-range attribute and placement-assist rules from MetalLadderBlock.PlacementHelper, GirderPlacementHelper, CopycatStepBlock.PlacementHelper and PoleHelper in src/{decor,girders,copycats,extendo}.rs.
* `src/{transport,actors,deployer,roller}.rs` — Create 6.0.10-280 (MIT),
  MountedContraption.addExtraInventories, MountedStorageManager.attachExternal,
  MovementBehaviour.collectOrDropItem, BlockBreakingMovementBehaviour,
  DeployerMovementBehaviour and RollerMovementBehaviour. Mounted actors use
  the actual attached chest-cart slots, not a copy of the vehicle's NBT.

* `src/railway/{train.rs,station/ui.rs}` — Create 6.0.10-280 (MIT),
  StationBlockEntity.tick/resolveFlagAngle, StationRenderer.renderFlag and
  AllSoundEvents.WrappedSoundEntry; Catnip/Ponder 1.0.82 LerpedFloat (MIT).
  Existing external models/sound events are referenced; none were copied.

* `src/railway/{train.rs,train/doors.rs,train/visual.rs}` — Create 6.0.10-280
  (MIT), SlidingDoorMovementBehaviour.shouldOpen/shouldUpdate/tickOpen/tick,
  AbstractContraptionEntity.shouldActorTrigger and Catnip LerpedFloat.settled.
  DeployerMovementBehaviour. Native chest-cart slots use the SDK entity capability.
* `src/cardboard.rs`, `src/advancements.rs` и серверный вызов в `src/lib.rs`:
  `SmithingMenuMixin.create$awardAdvancementWhenTrimmingCardboardArmor` и
  `AllAdvancements.CARDBOARD_ARMOR_TRIM` (Create 6.0.10-280, MIT).

- Create 6.0.10-280 (MIT): `ToolboxHandlerClient.onKeyInput/onPickItem` и `RadialToolboxMenu.keyPressed/mouseClicked/removed/renderWindow`, порядок UUID, клавиатурные переходы и предметы в радиальном меню: `src/toolbelt_ui.rs`, `src/mixins/toolbelt_hotbar.rs`, `src/lib.rs`.
- Create 6.0.10-280 (MIT): ClipboardEntry.CODEC, ClipboardScreen.renderWindow
  и ClipboardValueSettingsHandler.interact (копирование строк), в
  src/clipboard.rs и src/clipboard_ui.rs. Значки рендерятся из стеков, без копии ассетов.
- Create 6.0.10-280 (MIT): `ExtendoGripItem.doesSneakBypassUse`, в
  src/extendo.rs и правиле src/lib.rs. Фазы клика и предикат двух рук
  сверены с контрактами NeoForge 21.1.228; его код не копировался.

* `src/displaylink.rs`, `src/railway/operations/schedule{.rs,/status.rs}` —
  Create 6.0.10-280 (MIT): AllDisplaySources, ObservedTrainNameSource,
  TrainStatusDisplaySource, ScheduleRuntime.getWaitingStatus, TimedWaitCondition,
  TimeOfDayCondition, PlayerPassengerCondition, StationPoweredCondition,
  StationUnloadedCondition, IdleCargoCondition, RedstoneLinkCondition and
  item/fluid threshold status. Translations come from the external Create jar.

- Train schedule transit observations (`src/railway/operations/schedule/transit.rs`): Create 6.0.10-280 (MIT), `ScheduleRuntime.tick/destinationReached/write/read`.

- Static and assembled bogey visual anchors (`src/railway/station.rs`, `src/railway/train/visual.rs`): Create 6.0.10-280 (MIT), `BogeyBlockEntityRenderer.render`, `BogeyStyle.render`, `CarriageContraptionVisual.beginFrame` and `CarriageContraptionEntityRenderer.translateBogey`. Uses only externally loaded models.
* `src/railway/roller_profile.rs`, `src/roller.rs`: Create 6.0.10-280 (MIT), `RollerMovementBehaviour.createHeightProfileForTracks/getPositionsToBreak/triggerPaver`, `RollerTravellingPoint.edgeTraversedFrom`, `TrackPaverV2.pave/paveStraight/paveCurve` и `PaveTask`.
- Create 6.0.10-280 (MIT), `ClipboardScreen.sendIfEditingBlock/reopenWith/removed`,
  `ClipboardEditPacket.handle` и `ClipboardBlockEntity.onEditedBy/readClientSide`:
  `src/clipboard.rs`, `src/clipboard_ui.rs`. Обёртка UiMsg и код Horizon
  не менялись; редакция и автор передаются нативным update tag самого мода.
- Train arrival boards (`src/railway/operations/schedule/predictions.rs`, `src/railway/train.rs`, `src/railway/train/persist.rs`, `src/displaylink.rs`, `src/displaylink/station_summary.rs`): Create 6.0.10-280 (MIT), `Navigation.startNavigation/write/read`, `ScheduleRuntime.submitPredictions/predictForEntry/estimateStayDuration/createPrediction`, `GlobalTrainDisplayData`, `StationSummaryDisplaySource`, `AllDisplaySources` and `ScrollInput`. Localization stays in the original resource JAR.

- Station assembly controls (`src/railway/station/ui.rs`, `src/railway/station.rs`): Create 6.0.10-280 (MIT), `StationScreen.init/tickTrainDisplay/updateAssemblyTooltip`, `AssemblyScreen.init/tick/renderWindow`, `IconButton.doRender`, `WideIconButton.drawBg`, `AllGuiTextures`, and `TrackTargetingBehaviour.isOrthogonal`. Original textures and strings are read from the existing resource JAR; no copies are bundled.
- Create 6.0.10-280 (MIT), `CreateJEI` — названия и станки категорий в
  `src/create_jei.rs`. Сторонний Horizon JEI 0.6.2, codefreak558,
  https://github.com/codefreak558/horizon-jei (MIT), подключается через его
  публичное необязательное API; его код и ассеты в мод не копируются.
- Train control render ownership (`src/lib.rs`, `src/railway/train/controls.rs`): Create 6.0.10-280 (MIT), `ControlsBlock.updateShape`, `ControlsMovementBehaviour.renderInContraption` and `ControlsRenderer.render`. No original model or texture is copied.

- Train arrival prompt (`src/railway/train/hud.rs`): Create 6.0.10-280 (MIT), `TrainHUD.tick/renderOverlay`, `TrainPromptPacket.handle` and `CarriageContraptionEntity.displayApproachStationMessage/control` (30-tick display retention, original name colours and key-binding argument). The resource JAR remains external.
- `src/copycats.rs` and `tools/audit_decor_visuals.py`: Create 6.0.10-280 (MIT),
  `CopycatBarsModel.getCroppedQuads`, `CopycatPanelBlock.hidesNeighborFace`, and
  read-only verification of the original `copycat_panel/bars` / `bars_vertical`
  resource routing. No Create visuals or sounds are distributed in this patch.
- `src/mysterious_clock.rs` (client hand motion), `src/create.rs` (native
  tick/render hookup), and `src/kinetics.rs` (client lifecycle): Create
  6.0.10-280 (MIT), `CuckooClockBlockEntity.moveHands` and `tick`; Catnip
  (MIT), `LerpedFloat.angular/tickChaser`, EXP chaser and
  `AngleHelper.getShortestAngleDiff`. No resource copying.

- Create 6.0.10-280 (MIT), SchematicHandler.render / SchematicRenderer
  / Catnip SchematicLevel (свет и режим предпросмотра) — в
  src/schematic_preview.rs и src/schematic_ui.rs. Дополнительный список
  моделирования хранит ссылки на блокстейты vanilla 26.3/Create 6.0.10-280
  и параметры; модели, текстуры и код движка не копируются.

- Rail-side overlay placement and power lamp (`src/railway/track_overlay.rs`, `src/railway/station/ui.rs`, `src/railway/operations/mod.rs`, `src/railway/curve_point.rs`): Create 6.0.10-280 (MIT), `TrackBlock.prepareTrackOverlay`, `TrackTargetingBehaviour.render`, `SignalRenderer.renderSafe`, `SignalBlockEntity.SignalState.isRedLight`; Catnip `AnimationTickHolder.getRenderTime` from Ponder 1.0.82 (MIT). The original assets are only referenced.
* `src/ponder.rs`, `src/ponder_story.rs`: Ponder 1.0.82+mc1.21.1
  (MIT): PonderCommand, PonderIndexScreen, PonderUI, PonderProgressBar,
  PonderButton, PonderGuiTextures, scene instruction timing/selection.
  Create 6.0.10-280 (MIT): AllCreatePonderScenes, KineticsScenes.
  The NBT templates and original Create language resources are read from the
  existing pinned Create JAR; no upstream assets are copied into the mod.
* `tools/gen_ponder_census.py` and its documentation output: inspect
  AllCreatePonderScenes, AllCreatePonderTags and component ids from the
  same pinned Create source JAR (MIT). They are not a Ponder runtime.

* `src/ponder.rs`: live interface labels for the consumed keys from
  the original Ponder 1.0.82 `en_us.json` / `ru_ru.json`, including
  navigation and index strings. The preview's missing-asset messages
  are separate. Two authored `assets/physblock/items/ponder_*_encased_shaft.json`
  only reference the original model ids in the existing Create JAR.

- `compat.jei.CreateJEI`, `compat.jei.category.SequencedAssemblyCategory`
  и `compat.jei.category.MechanicalCraftingCategory` (Create 6.0.10, MIT) —
  сверены категории, иконки, шаги, вероятности и форма сетки для
  `src/create_jei_extra.rs`; штатные данные не переписывались и
  программный интерфейс Horizon JEI не изменён.
- `src/shop.rs`: Create 6.0.10-280 (MIT), Cutout pass
  `TableClothRenderer.renderSafe`, range from
  `TableClothFilteringBehaviour.getRenderDistance`, original item transforms
  in `ValueBoxTransform`, `ValueBoxRenderer.renderItemIntoValueBox/customZOffset`
  and `FilteringRenderer.renderOnBlockEntity`. Only uses original referenced art.

* Create 6.0.10-280 (MIT): CarriageContraptionEntity.startControlling,
  Navigation.cancelNavigation, ScheduleRuntime (Paused, stop and resume),
  ScheduleItemEntityInteraction, ConductorBlockInteractionBehavior, TrainStatusDisplaySource,
  GlobalTrainDisplayData and SlidingDoorMovementBehaviour.shouldOpen inform persisted
  timetable suspension and the platform/signal regression in src/railway/train.rs,
  src/railway/train/{controls,doors}.rs, src/railway/operations/schedule.rs and
  src/railway/operations/schedule/{status,predictions}.rs. Original strings referenced by key.

* Create 6.0.10-280 (MIT): CarriageContraptionEntity.startControlling/control,
  Train.frontSignalListener, Navigation.tick, SignalBoundary.canNavigateVia,
  SignalEdgeGroup.isOccupiedUnless/walkIntersecting and AllAdvancements.RED_SIGNAL
  inform the direct-driver signal mode in src/railway/train.rs,
  src/railway/operations/{mod,sections,intersections}.rs and src/advancements.rs.
  The existing advancement data and original localization remain unchanged.
* `tools/PonderSourceIr.java`, `tools/trace_ponder_source.py`,
  `docs/ponder-source-checkpoint.json`: read-only source analysis of
  official Create 6.0.10-280 storyboard Java (MIT) and pinned template
  metadata. No upstream source is executed or bundled from the archive.
* `tools/lower_ponder.py`, `src/ponder_deployer.generated.rs` and the Ponder
  preview Deployer arm path project Create 6.0.10-280's `DeployerScenes.redstone`,
  `CreateSceneBuilder.moveDeployer` and `AnimateBlockEntityInstruction` (MIT)
  through the existing renderer. The motion/effects/title keys refer to exact
  source operations; no original JAR, NBT or model is copied into this package.

* `src/moving_pick.rs`: body-local outline ray selection based on Create
  6.0.10-280 (MIT), `ContraptionHandlerClient.getRayInputs/rayTraceContraption`.
  Actual shape clipping, block cloning, component filtering and inventory
  selection are calls into the pinned Horizon engine, not copied assets.

- `compat.jei.category.SequencedAssemblyCategory`,
  `compat.jei.category.sequencedAssembly.SequencedAssemblySubCategory`,
  `foundation.gui.AllGuiTextures` и `foundation.gui.AllIcons` (Create
  6.0.10, MIT) — порядок, исходные размеры, позиции и подсказки для
  `src/jei/sequence_panel.rs`. Ассеты не копировались.
* `src/jei/sequence_scene.rs`: Create 6.0.10-280 `SequencedAssemblySubCategory`,
  `AnimatedKinetics`, `AnimatedDeployer`, `AnimatedPress`, `AnimatedSpout`;
  Ponder/Catnip 1.0.82 `GuiGameElement`, `UIRenderHelper`, `FluidRenderHelper`
  (MIT). The native miniature refers to original model/texture IDs and
  projects original transforms/UV tiles; no upstream resources are bundled.
* `src/ponder.rs`: Ponder 1.0.82 `PonderUI`, `PonderProgressBar`,
  `PonderScene.SceneTransform`, `TextWindowElement`, `PonderGuiTextures`,
  `KeyframeInstruction` and Catnip `BoxElement` / `UIRenderHelper`
  implementation references (MIT), plus eight Create 6.0.10-280 source
  scene clocks. `tools/prepare_ponder_art.py` builds a passive external layer
  from the exact user-supplied nested original, without including source or
  artwork in the Physblock package.

* Train plot membership and signed expansion in src/railway/train/cells.rs,
  src/railway/train/{assemble,persist}.rs, src/lib.rs and src/plotsrv.rs are
  Horizon-only persistence/readback fixes, not new Create assets or Java
  mechanisms. Source-world move still uses the original-styled CarriageContraption
  assembly/disassembly recorded above.

* `src/railway/operations/schedule/ui{.rs,/layout.rs,/paint.rs}`: the
  Create 6.0.10-280 (MIT) `ScheduleScreen`, `ScheduleMenu` and
  `Schedule` supply atlas coordinates, cards, clipping, original control
  order and slot layouts; fields refer to `TextScheduleInstruction`,
  `ChangeThrottleInstruction`, `TimedWaitCondition`,
  `TimeOfDayCondition`, `PlayerPassengerCondition`,
  `CargoThresholdCondition` and `RedstoneLinkCondition`. The native
  Horizon entry widgets, input and saved-component bridge are not copied
  from Java. No Create source or assets are bundled by this change.

* `src/create_outlines.rs`, `src/arm.rs`: Create 6.0.10-280
  ArmInteractionPointHandler / ArmInteractionPoint.Mode and Catnip 1.0.82
  Outline.bufferCuboidLine, AABBOutline, Outliner (MIT), geometry, colors,
  camera inflation and edge-width fade. No upstream art copied.

* `src/railway/preview.rs`: Create 6.0.10-280 TrackPlacement.clientTick/line
  and Catnip 1.0.82 Color.mixColors, LerpedFloat.tickChaser/EXP, LineOutline,
  Outliner (MIT); physical stroke widths, curve dashes, validity colors,
  and expiry geometry. No assets copied.

* `src/railway/outline.rs`: Create 6.0.10-280 TrackBlockOutline.walkShapes/
  renderShape, TrackVoxelShapes, TrackShape (MIT), custom targeted stock
  rail shapes, rotations and translucent selection colors. No assets copied.
* `tools/lower_ponder_circuits.py`, `src/ponder_circuits.generated.rs`:
  source-checked display timeline for Create 6.0.10-280
  `RedstoneScenes.poweredLatch/poweredToggleLatch` (MIT); Ponder 1.0.82
  `PonderSceneBuilder.toggleRedstonePower` / `KeyframeInstruction`.
  Original NBT, UI language and baked blocks are read from pinned resource
  packs, not copied or simulated on the real level.
* `src/ponder.rs::latch_input/overlay_fade`: Ponder 1.0.82 (MIT)
  `InputWindowElement.render`, `PonderUI.renderSpeechBox`, and
  `FadeInOutInstruction.tick` supply the exact itemless RMB box
  placement, sprite coordinates and fade. No original graphics bundled.
* `src/ponder_story.rs` / `src/ponder/orbit.rs` / scene rotor carrier:
  Create 6.0.10-280 (MIT) `KineticsScenes.largeCogAsRelay`,
  `CreateSceneBuilder.EffectInstructions.rotationIndicator`,
  `RotationIndicatorParticle`, `IRotate.SpeedLevel`, `CogWheelBlock`
  and their Catnip axis helper; Ponder 1.0.82 (MIT)
  `DisplayWorldSectionInstruction`, `FadeIntoSceneInstruction`,
  `FadeOutOfSceneInstruction`, `WorldSectionElementImpl` and
  `PonderScene.SceneTransform` supply coordinates, timing, orbit and
  section transforms. The Horizon particle descriptor refers to the
  original vanilla glitter art by identifier; it bundles no textures.
* `src/ponder/belt.rs`, `src/ponder_story.rs`, `src/ponder/rotors.rs`:
  Create 6.0.10-280 (MIT) `KineticsScenes.gearbox`, `BeltRenderer`,
  `GearboxRenderer`, Catnip `DefaultSuperByteBuffer.shiftUVScrolling`,
  and Create direction indicators supply the exact models' coordinates,
  transforms, UV scale, scroll, and source-relative signs. No upstream
  art is bundled: runtime reads pinned model files and the full-scroll
  alias uses a declarative atlas entry over the existing original PNG.

- Railway ground hints derive from Create 6.0.10 TrackPlacement.clientTick and
  Ponder/Catnip 1.0.82 BlockClusterOutline (MIT). The original
  `create:textures/special/thin_checkerboard.png` is sampled from the existing
  passive Create resource JAR, not duplicated or reimplemented.
* `src/ponder_story.rs`, `src/ponder.rs`, `src/ponder/orbit.rs`:
  Create 6.0.10-280 (MIT) `KineticsScenes.speedometer/gauge`,
  `SpeedGaugeBlockEntity.getDialTarget`, `GaugeBlockEntity.tick` and
  `CogWheelBlock`; Ponder 1.0.82 (MIT) `InputWindowElement.render`
  and `PonderUI.renderSpeechBox`. Refer to original clipped NBT/model
  and widgets already in pinned resources; no art bundled.
* `tools/lower_ponder_analog.py`, `src/ponder_analog.generated.rs`,
  `src/ponder_story.rs` / `src/ponder.rs`: Create 6.0.10-280 (MIT)
  `RedstoneScenes.analogLever`, `AnalogLeverBlockEntity` and
  `AnalogLeverRenderer`, Catnip 1.0.82 (MIT) `LerpedFloat.Chaser.EXP`,
  Ponder `InputWindowElement`; source bindings, timing, display
  states and the isolated lever chaser. Original model/font/assets
  are used by identifier through their existing JARs, not bundled.
- Free-curve cursor derives its visual shape/eligibility from Create
  6.0.10 TrackBlockOutline and TrackRenderer (MIT). There are no new assets.
* `src/ponder_story.rs`, `src/ponder.rs`, `src/ponder/rotors.rs`,
  `src/create.rs` (Ponder branch only): Create 6.0.10-280 (MIT)
  `ChainDriveScenes.chainDriveAsRelay`, `KineticsScenes.cogsSpeedUp`,
  `ShaftRenderer`; Ponder 1.0.82 (MIT) `AnimateElementInstruction`,
  `WorldSectionElementImpl`, `SelectionImpl.Simple` and
  `InputWindowElement`: schedules, common section pivot and source
  transforms/builders. Assets and NBT are read from official pinned
  resources, never bundled.
* Исправления Horizon 19 декабря (Create 6.0.10-280, MIT; данные сгенерированы датагеном Create):
  `data/create/damage_type/{crush,fan_fire,fan_lava,run_over,mechanical_drill,mechanical_saw}.json`
  (`CreateDamageSources`, `AllDamageTypes`); теги `minecraft:{is_fire,bypasses_armor}` для них;
  таблицы добычи `data/create/loot_table/blocks/` для 16 блоков (обшитые шестерни, спаут,
  трубы, бак, слив, насос, маховик, измеритель нагрузки, регулятор скорости, цепной
  конвейер, copycat, структура колеса) — из JAR, переписаны в форму 26.3 по правилам
  `horizon-port-pack` (`tools/upgrade_loot_263.py`); `worldgen/feature/zinc_ore.json` в
  форме 26.3. `src/fx.rs::hurt_typed` и точки урона в `src/actors.rs`, `src/crushing.rs`,
  `src/mech.rs`, `src/potato.rs` — по `CrushingWheelControllerBlockEntity`,
  `FanProcessingType.affectEntity`, `PotatoProjectileEntity`. Ассеты не копируются.
* Слоистые залежи и металлические леса (Create 6.0.10-280, MIT), 19 декабря:
  `src/layered_ore.rs` — `infrastructure/worldgen/LayeredOreFeature`, `LayeredOreConfiguration`,
  `LayerPattern` (`rollNext`, `Layer.rollBlock`); шум Simplex написан заново по общедоступному
  описанию алгоритма (Stefan Gustavson, общественное достояние).
  `data/create/worldgen/{feature,placed_feature}/striated_ores_{overworld,nether}.json` и
  `data/create/neoforge/biome_modifier/striated_ores_*.json` — сгенерированные данные Create
  (без обёртки `config` и фильтра `create:config_filter`).
  `src/scaffold.rs` — `content/decoration/MetalScaffoldingBlock`, `AllShapes.SCAFFOLD_HALF/FULL`,
  `BuilderTransformers.scaffold`; `data/create/horizon/block/*_scaffolding.json`,
  `data/create/loot_table/blocks/*_scaffolding.json`, `data/create/recipe/*_scaffolding_*`.
  `src/txundo.rs` — свой код (журнал отката хранилищ машин), без заимствований.
  Ассеты не копируются: модели и текстуры лесов — из jar Create.

### Horizon — обновление совместимости с Create 6.0.10-280 (MIT)
* src/sawing.rs — SawBlockEntity, ProcessingInventory, CRecipes, PackageItem (подача, сохранение, упаковки).
* src/ejector.rs, src/createui.rs, src/create.rs — EjectorBlockEntity.EjectorSlot, DepotBehaviour, ScrollValueBehaviour, ValueSettingsBoard.
* src/actors.rs, src/processing.rs, src/crushing.rs — HarvesterMovementBehaviour, MillstoneBlockEntity, MechanicalMixerBlockEntity, CrushingWheelControllerBlockEntity, ProcessingInventory.
* src/arm.rs, src/arm/ — ArmInteractionPointHandler, ArmInteractionPoint, ArmBlockEntity.
* src/railway/ — TrackPlacement, TrackPaver, TrackShape, TrackTargetingBehaviour, TrackTargetingBlockItem, TrackBlockItem.
* src/backtank.rs, src/backtank/air.rs — BacktankUtil, BacktankBlockEntity, AllDataComponents.
* src/ponder*, src/create.rs, src/redstone.rs — KineticsScenes, RedstoneScenes, Ponder registration and scene playback. Original artwork and scenes are loaded at runtime from external resources.

### Horizon — extended scenes and curved tracks, Create 6.0.10-280 (MIT)
* src/ponder_extended.generated.rs and src/ponder_tags.generated.rs — AllCreatePonderScenes, AllCreatePonderTags and the registered storyboard methods in com.simibubi.create.infrastructure.ponder.scenes. Static schedule conversion by tools/expand_ponder.py and PonderSourceIr.java. Original NBT, textures and translated text are not redistributed. Partial support for scripted callbacks, entity effects and simulated inventories.
* src/ponder.rs, src/ponder_story.rs and src/ponder/native_sections.rs — Ponder world sections, movement, rotations and overlay timing.
* src/railway/{mod,geometry,paving}.rs and src/kinetics.rs — BezierConnection.GirderAngles, BezierConnection.getGirderItemCost, BezierConnection.spawnItems, TrackPlacement, TrackRenderer, AllPartialModels.
* src/arm.rs, src/kinetics.rs and src/clicks.rs — ArmBlock.useItemOn, ArmBlockEntity and ArmRenderer (goggles).
* src/processing.rs — CreateCrushingRecipeGen optional ore tag checks on the loaded server resource stack.

* Установка кинетики, `src/mech.rs`: Create 6.0.10 (MIT), `CreativeMotorBlock`, `DirectionalKineticBlock`, `RotatedPillarKineticBlock`, `AbstractShaftBlock`, `EncasedFanBlock`, `CogWheelBlock`; сверены правила выбора направления и исключения.

### Connected face mappings (Create 6.0.10)
The OptiFine CTM mapping and unstitch atlas JSON for ordinary windows and casings
are derived from Create's `AllSpriteShifts`, `AllCTTypes`,
`ConnectedTextureBehaviour`, `WindowGen` and `AllPaletteBlocks` (MIT).
Original Create texture sheets are referenced from the pinned dependency JAR;
no Create texture pixels, generated tiles, or other assets are bundled here.

### Kinetics, fan processing and contraption rules (Create 6.0.10, MIT)
* `src/kinetics.rs`, `src/create.rs`: `RotationPropagator`, `GeneratingKineticBlockEntity`, `KineticNetwork`.
* `src/mech.rs`, `src/material_washing.rs`: `AllFanProcessingTypes.BlastingType` / `SmokingType` / `HauntingType`,
  `FanProcessing.applyProcessing`, `AirCurrent.getFlowLimit` / `shouldAlwaysPass`; tag `create:fan_transparent`.
* `src/contraption.rs`: `BlockMovementChecksImpl`; tag `create:brittle`.

### JEI pages for Horizon (`third_party/jei_horizon`)
* Base: JEI for Horizon 0.4.8 (mezz; ckris Gamer / Hark, MIT), changes listed in its `NOTICE`.
* `src/create.rs`, `src/create/*`: Create 6.0.10-280 (MIT) `compat.jei.CreateJEI`, `category/*`,
  `category/animations/*`, `category/sequencedAssembly/*`, `ToolboxColoringRecipeMaker`,
  `LogStrippingFakeRecipes`, `PotionFluidHandler`, `ItemHelper.condenseIngredients`,
  `SandPaperItemRenderer`. No Create assets are bundled.

## 23 December 2026: ejector, spout, open pipes, trains (Create 6.0.10, MIT)

* `src/ejector.rs`, `src/transport.rs` — EjectorBlockEntity (ejectIfTriggered, launchItems,
  addToLaunchedItems, getTargetOpenInv, scanTrajectoryForObstacles, activateDeferred),
  EjectorBlock.isSuppressingBounce, EjectorElytraPacket,
  DirectBeltInputBehaviour.tryExportingToBeltFunnel.
* `src/fluids.rs` — SpoutBlockEntity.tick/spawnSplash, AllBlockSpoutingBehaviours,
  StateChangingBehavior, CauldronSpoutingBehavior.
* `src/openpipe.rs`, `src/fluids.rs` — OpenEndedPipe, OpenPipeEffectHandler, WaterEffectHandler,
  LavaEffectHandler, MilkEffectHandler, TeaEffectHandler, PotionEffectHandler,
  FluidReactions.handlePipeSpillCollisionFallback.
* `src/railway/train/roadkill.rs`, `src/client.rs` — ContraptionCollider.handleDamageFromTrain,
  TrainCollisionPacket.
* `src/potion_palette.rs` (`potion_effects`) — factual durations and amplifiers of Minecraft
  Java 1.21.1 potions, extracted by `tools/gen_potion_palette.py`.

## 23 December 2026: contraptions, portals, advancements, JEI transfer (Create 6.0.10, MIT)

* `src/contraption.rs`, `src/exception.rs` — Contraption (moveBelt, moveBlock, movement limits),
  AssemblyException, IDisplayAssemblyExceptions; Ponder catnip (MIT) TooltipHelper.
* `src/mounted.rs`, `src/mixins/mounted_dispense.rs` — DropperMovementBehaviour,
  DispenserMovementBehaviour, MountedDispenseBehavior, DefaultMountedDispenseBehavior,
  MountedProjectileDispenseBehavior, OptionalMountedDispenseBehavior,
  AllMountedDispenseItemBehaviors, DispenserBehaviorConverter, FunnelMovementBehaviour,
  ItemHelper.extract, AbstractContraptionEntity.shouldActorTrigger.
* `src/arm.rs` — AllArmInteractionPointTypes.
* `src/kinetics.rs` — SpeedControllerBlockEntity.getDesiredOutputSpeed, SpeedControllerBlock.
* `src/crushing.rs` — CrushingWheelControllerBlock.entityInside, CrushingWheelControllerBlockEntity.tick.
* `src/mech.rs` — WrenchItem, WrenchEventHandler; tag `create:wrench_pickup`.
* `src/material_washing.rs` — AllFanProcessingTypes.HauntingType.affectEntity.
* `src/railway/portal.rs` — TrackBlock.connectToPortal/updateShape/animateTick,
  TrackBlockEntity.bind/invalidate, PortalTrackProvider, AllPortalTracks, CubeParticle.
* `src/railway/train/{halves,riders,visual,roadkill}.rs`, `src/railway/portal.rs` —
  Carriage.DimensionalCarriageEntity (updateCutoff, minAllowedLocalCoord, maxAllowedLocalCoord,
  updatePassengerLoadout), Carriage.updateConductors, CarriageContraption (isHiddenInPortal,
  atSeam, withinVisible, getRenderedBlocks), CarriageContraptionEntity (spawnPortalParticles,
  updateRenderedPortalCutoff), CubeParticle, CubeParticleData.
* `src/transport.rs`, `src/mounted.rs`, `src/createui.rs` — FunnelBlockEntity,
  FilteringBehaviour, BeltFunnelInteractionHandler, ItemHelper (extraction amounts).
* `src/stockticker_client.rs` — StockKeeperRequestScreen (tag search).
* `src/processing.rs`, `src/mounted.rs`, `src/create_bells.rs` — BasinMovementBehaviour,
  CampfireMovementBehaviour, BellMovementBehaviour, HauntedBellMovementBehaviour.
* `src/railway/train/transfer.rs`, `src/railway/{network,train}.rs`, `src/railway/train/*` —
  Carriage (manageEntities, updateContraptionAnchors, travel), Carriage.DimensionalCarriageEntity,
  CarriageContraptionEntity, TrainStatus.doublePortal.
* Advancement triggers in the modules above, `src/advancements.rs` — PloughMovementBehaviour,
  DeployerMovementBehaviour, CarriageContraptionEntity, PotatoProjectileEntity,
  PackageEntity.centerPackage, ItemHelper.fromItemEntity, AbstractChuteBlock, FunnelBlock,
  FluidReactions, PipeConnection, TrackTargetingBlockItem, FactoryPanelBehaviour.
* `src/jei.rs`, `src/filterui.rs`, `src/filters.rs`, `src/blueprint.rs`,
  `src/railway/operations/schedule/ui.rs`, `third_party/jei_horizon/src/{link,transfer,create}.rs` —
  CreateJEI, GhostIngredientHandler, GhostItemSubmitPacket, SlotMover,
  StockKeeperGuiContainerHandler, StockKeeperTransferHandler, BlueprintTransferHandler,
  BlueprintAssignCompleteRecipePacket, BlueprintItem, PotionFluidSubtypeInterpreter.
* `src/stockcraft.rs`, `src/stockticker.rs`, `src/stockticker_client.rs` — CraftableBigItemStack,
  StockKeeperRequestScreen (crafting orders), SearchSyncMode,
  FactoryPanelScreen.convertRecipeToPackageOrderContext.
* `src/valueboard.rs`, `src/createui.rs`, `src/bearing.rs`, `src/roller.rs`, `src/contraption.rs`, `src/cart.rs`,
  `src/engine.rs`, `src/valve.rs`, `src/transport.rs`, `src/create.rs` — ValueSettingsScreen, ValueSettingsBoard,
  ValueSettingsFormatter, ValueSettingsClient, ScrollValueRenderer, ScrollOptionBehaviour, FilteringRenderer,
  ValueBox (TextValueBox, IconValueBox, ItemValueBox), ValueBoxTransform, CenteredSideValueBoxTransform,
  DirectionalExtenderScrollOptionSlot, CartAssemblerValueBoxTransform, BrassTunnelModeSlot, BrassDiodeScrollSlot,
  MotorValueBox, SteamEngineValueBox, ValueSettingsBehaviour.playFeedbackSound, AllGuiTextures, AllIcons
  (Create 6.0.10, MIT).
* `src/railway/operations/schedule.rs`, `src/frogport/mail.rs`, `src/railway/train/transfer.rs` —
  DeliverPackagesInstruction, FetchPackagesInstruction, GlobalPackagePort, TrainStatus (Create 6.0.10, MIT).
* `src/goggles.rs`, `src/createui.rs`, `src/steam.rs`, `src/whistle.rs`, `src/arm.rs`, `src/deployer.rs` —
  GoggleOverlayRenderer, IHaveGoggleInformation, IHaveHoveringInformation, IRotate (SpeedLevel, StressImpact),
  TooltipHelper, RemovedGuiUtils, BoilerData and the tooltips of the listed block entities (Create 6.0.10, MIT).
* `src/transport.rs` — ChuteBlockEntity (getItemMotion, pull and push of air) (Create 6.0.10, MIT).
* `src/railway/train.rs` — Train.tickPassiveSlowdown, Train.approachTargetSpeed (Create 6.0.10, MIT).

## Жёлоба Create 6.0.10 (MIT), 24 декабря
* `src/chute.rs` — AbstractChuteBlock, ChuteBlock, ChuteItem, SmartChuteBlock, ChuteBlockEntity,
  SmartChuteBlockEntity, ChuteItemHandler, ChuteRenderer, SmartChuteRenderer.
* `tools/gen_chute.py` — ChuteShapes, AllShapes.CHUTE.
* `src/potato.rs` (`ChuteAir`) — AirParticle, AirParticleData.
* `src/beltinv.rs`, `src/logistics.rs` (`take_centered`, `take_held`) — TransportedItemStackHandlerBehaviour,
  DepotBehaviour.applyToAllItems.

## Сверка с Create 6.0.10 и Create Simulated (MIT), 24 декабря
* `src/stabil.rs`, `src/bearing.rs`, `src/cart.rs`, `src/kinetics.rs` — StabilizedContraption,
  StabilizedBearingMovementBehaviour, StabilizedBearingVisual, Contraption (moveBearing, onEntityCreated),
  BearingContraption, ClockworkContraption, MountedContraption (canBeStabilized),
  OrientedContraptionEntity.updateOrientation, AbstractContraptionEntity (disassemble, tickActors).
* `src/logistics.rs`, `src/deployer.rs`, `src/clicks.rs` — MountedDepotInteractionBehaviour, DeployerMovingInteraction.
* `src/client.rs`, `src/railway/train/riders.rs` — ContraptionPlayerPassengerRotation,
  AbstractContraptionEntity.alignPassenger.
* `src/soundscape.rs` — SoundScapes, SoundScape, ContinuousSound, RepeatingSound.
* `src/valuesettings.rs`, `src/clipboard.rs`, `src/clipboard_ui.rs` — ClipboardValueSettingsHandler, ClipboardCloneable, ClipboardScreen.
* `src/arm.rs` — ArmInteractionPointHandler (selection modes).
* `src/wrenchmenu.rs` — RadialWrenchMenu, RadialWrenchHandler, UIRenderHelper.
* `src/chassisrange.rs` — ChassisRangeDisplay, BulkScrollValueBehaviour, BlockClusterOutline.
* `src/railway/curve_break.rs`, `src/railway/mod.rs` — CurvedTrackInteraction, CurvedTrackDestroyPacket, BezierConnection (refunds).
* `src/cobblegen.rs` — CobbleGenOptimisation.
* `src/elevator.rs`, `src/elevator_ui.rs`, `src/mounted.rs` — ElevatorContactBlock, ElevatorContactBlockEntity,
  ElevatorContactScreen, ElevatorContactEditPacket, ElevatorColumn, ContactMovementBehaviour, RedstoneContactItem.
* `src/controls.rs` — ContraptionControlsRenderer; `src/sliding_doors.rs`, `src/railway/train/doors.rs` —
  DoorControl, SlidingDoorMovementBehaviour.
* `src/railway/train.rs`, `src/railway/train/*` — TrainStatus, TrainRelocator, Navigation (conductor rules).
* `src/railway/station.rs`, `src/railway/station/ui.rs` — StationScreen, AbstractStationScreen, AssemblyScreen,
  TrainIconType, TrainEditPacket, StationBlockEntity (assembly errors), SelectionScrollInput.
* `src/suggest.rs`, `src/frogport.rs` — DestinationSuggestions, AddressEditBox, AddressEditBoxHelper,
  ScheduleScreen.getViableStations, PackagePortBlockEntity.addAddressToClipboard.
* `src/railway/operations/schedule.rs`, `src/railway/operations/schedule/ui.rs` — ScheduleItem, ScheduleItemEntityInteraction,
  tooltips of schedule instructions and conditions.
* `src/super_glue.rs`, `src/glue_removal.rs` — SuperGlueSelectionHandler, SuperGlueEntity.spawnParticles.
* `src/bigwheel.rs` — LargeWaterWheelBlockItem; `src/ejector.rs` — EjectorTargetHandler, EjectorItem, EjectorPlacementPacket.
* `src/packager.rs` — PackagerBlock.getStateForPlacement; `src/cart.rs` — MinecartContraptionItem, ContraptionPickupLimiting.
* `src/schematics.rs`, `src/schematic_ui.rs`, `src/schematicannon.rs` — SchematicAndQuillHandler, SchematicPromptScreen,
  SchematicEditScreen, SchematicannonBlockEntity.
* `src/threshold_ui.rs` — ThresholdSwitchScreen; `src/steam.rs` — BoilerDisplaySource; `src/worldshaper.rs` — ZapperItem (tooltip).
* `src/factory_ui.rs` — FactoryPanelScreen (crafting mode); `src/stockticker_client.rs` — StockKeeperRequestScreen (schematic list).
* Create Simulated: `src/honey.rs` — HoneyGlueClientHandler, HoneyGlueMaxSizing, HoneyGlueEntity, HoneyGlueItem and packets.
* Create Simulated: `src/rope.rs`, `src/zipline.rs` — ClientRopeItemHandler, RopeItem, ZiplineClientManager, RopeRidingPacket,
  RopeBreakPacket, RopeHolderBlock, RopeStrandHolderBehavior.
* Create Simulated: `src/assembler.rs`, `src/contraption.rs` — PhysicsAssemblerBlock, PhysicsAssemblerBlockEntity,
  PhysicsAssemblerRenderer, PhysicsAssemblerGUIHandler and packets, BlockHoldInteraction, HoldTip, SimAssemblyHelper,
  SimAssemblyContraption, SimBlockMovementChecks, AeroBlockMovementChecks.
* `src/railway/operations/schedule.rs`, `src/railway/station.rs` — SharedDepotBlockMethods.onLanded, StationBlock, DepotRenderer (schedule on a station).
* All Ponder scenes: `assets/physblock/ponder/index.json` and `assets/physblock/ponder/scenes/*.json` are compiled by
  `tools/gen_ponder_scenes.py` from the storyboards of Create 6.0.10-280 (MIT): `com.simibubi.create.infrastructure.ponder.scenes.**`,
  `AllCreatePonderScenes`, `AllCreatePonderTags`, `CreateSceneBuilder`, `PonderHilo`. Texts and `.nbt` templates stay in Create's own jar.
* `src/ponder/{script,stage,show,library,adapt}.rs` — Ponder 1.0.82 (MIT): PonderScene, PonderUI, PonderSceneBuilder and its instructions,
  PonderIndex, PonderTag screens, WorldSectionElementImpl, ParrotElementImpl, ParrotPose, MinecartElementImpl, TextWindowElement,
  InputWindowElement; Create: CreateSceneBuilder instructions and the block entity `write`/`read` formats of the templates.

## Настройки Create 6.0.10 и Ponder/Catnip 1.0.82 (MIT), 25 декабря

* `src/cfg.rs`, `src/cfg/table.rs` (пишет `tools/gen_config.py`), `src/cfg/doc.rs` — AllConfigs, CClient, CCommon, CServer и
  остальные классы `infrastructure/config`, ConfigBase, ConfigDrivenFeatureEntry (`create:config_filter`).
* `src/cfg/ui.rs`, `src/cfg/source.rs` — Catnip: BaseConfigScreen, ConfigScreen, SubMenuConfigScreen, ConfigScreenList,
  ConfigModListScreen, ConfigHelper, ConfirmationScreen, ConfigTextField, HintableTextFieldWidget, `config/ui/entries/*`,
  ConfigCommand, BoxWidget, BoxElement, UIRenderHelper, PhysicalFloat; Create: CreateMainMenuScreen, OpenCreateMenuButton,
  GoggleConfigScreen, OverlayConfigCommand.
* `src/item_tips.rs` — ItemDescription, KineticStats, TooltipHelper.
* `src/client.rs` — CameraDistanceModifier; `src/potato.rs`, `src/chute.rs` — AirFlowParticle.
* Create Aeronautics: `src/steam.rs` — BoilerDataMixin (потребители пара кроме двигателей); `src/api/values.rs`,
  `src/createui.rs` — HotAirBurnerValueBehaviour (число с шагом).
* Create Aeronautics: `src/propellers.rs`, `src/kinetics.rs` — BasePropellerBlockEntity, PropellerActorBehaviour (разгон,
  тяга, строки очков); `src/api/airflow.rs` — поток воздуха и его частицы оттуда же; `src/api/bearings.rs`,
  `src/bearing.rs`, `src/physics.rs` — PropellerBearingBlockEntity, GyroscopicPropellerBearingBlockEntity (остановка,
  наклон оси).
* Create Aeronautics: `src/potato.rs` (`launch`, множитель урона) — MountedPotatoCannonBlockEntity, PotatoProjectileEntityMixin.
* Sable (MIT, RyanHCode, https://github.com/ryanhcode/sable): `src/levitation.rs` — FloatingBlockController, FloatingBlockData, FloatingBlockMaterial.

## Create Aeronautics and Create Simulated (MIT), 27 December

Copyright (c) The Simulated Team / The Creators of Aeronautics (Creators-of-Aeronautics/Simulated-Project). Code only:
their models, textures and sounds are All Rights Reserved, stay in the original files and are not copied.

* Create Aeronautics: `src/balloon.rs` — envelopes and their encased shafts, balloons and lifting gas, the adjustable burner,
  the steam vent.
* Create Aeronautics: `src/bigprops.rs` — propeller bearing, gyroscopic propeller bearing, smart propeller, BearingSlowdownController.
* Create Aeronautics: `src/levitite.rs` — LevititeBlendHelper, LevititeBlendTicker, LevititeCrystallizerManager and the
  propagation contexts.
* Create Aeronautics: `src/bigcannon.rs` — MountedPotatoCannonBlock, MountedPotatoCannonBlockEntity,
  MountedPotatoCannonInventory, MountedPotatoCannonRenderer.
* Create Simulated: `src/symsail.rs` — SymmetricSailBlock, SymmetricSailPlacementHelper.
* `qa/aero_data.py` and the blocks, recipes, drops and tags it writes under `data/aeronautics` and `data/simulated`.

## Create Crafts & Additions

https://github.com/mrh0/createaddition, version 1.7.3 (branch 1.21.1, `5be271b`). `src/addons/crafts.rs` is a port of its code;
`assets/createaddition/` and `data/createaddition/` are its models, pictures, texts and data, converted by
`tools/import_crafts_additions.py`.

```
MIT License

Copyright (c) 2024 MRH

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

This repository includes audio from:
- pixabay.com LICENSE: https://pixabay.com/service/license-summary/
- freesound.org LICENSE: https://creativecommons.org/publicdomain/zero/1.0/
```

## Falling Trees Physics

https://github.com/PhillXD/Falling-Trees, commit `9d6e52f`. `src/addons/falling_trees.rs`, `src/addons/falling_trees/find.rs` and
`data/fallingtrees/` are a port of its code and settings. MIT, Copyright (c) 2026 Phillip: `LICENSE-falling-trees.txt`.

## Create Deco

https://github.com/talrey/CreateDeco (branch 1.21-neo, `0863b77`) by talrey. `src/addons/deco.rs`, `data/createdeco/` and
`assets/createdeco/` come from it, pictures included. CC0 1.0: `LICENSE-create-deco.txt`. Modrinth lists the mod as MIT;
the line "All Rights Reserved" in its `gradle.properties` is the default of the mod template.

## Farmer's Delight

https://github.com/vectorwing/FarmersDelight (branch 1.21, `44d06e4`). `src/addons/farmers.rs` and `src/addons/farmers/` are a
port of its code; `assets/farmersdelight/` and `data/farmersdelight/` are its models, pictures, sounds, texts and data, converted
by `tools/import_farmers_delight.py`.

```
MIT License

Copyright (c) 2020 vectorwing

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Create: Loconautics

Create: Loconautics by Lycoris, versions 0.1.5BETA and 0.1.6BETA (commit `2335037`). `src/addons/loconautics.rs`,
`src/addons/loconautics/` and `data/loconautics/` are a port of its code and data. MIT, Copyright (c) 2026 Lycoris:
`LICENSE-loconautics.txt`. Its pictures, models, sounds and texts are All Rights Reserved and are not included:
the game reads them from the original file, which the launcher fetches with the player's permission.

## Create: Design n' Decor

https://github.com/DrMango14/Create-Design-n-Decor (branch 1.21.1, `f022793`) by BBB (DrMangoTea, LopyLuna, Pepa).
`src/addons/dndecor.rs` and `data/dndecor/` are a port of its code and data. MIT, Copyright (c) 2025 BBB:
`LICENSE-design-n-decor.txt`. Its pictures, models and texts are All Rights Reserved and are not included: the game
reads them from the original file on Modrinth, which the launcher fetches with the player's permission.

## Just Enough Items

`src/viewer/` and `assets/create_jei/` (interface textures and texts) come from Just Enough Items by mezz
(https://github.com/mezz/JustEnoughItems) in the Horizon port 0.4.9 by ckris Gamer / Hark. MIT, see
`LICENSE-jei.txt`. The pages of Create follow `com.simibubi.create.compat.jei` (Create 6.0.10, MIT); its
textures are read from the player's own copy of Create. The pages of Crafts & Additions and Farmer's Delight
follow those mods' own JEI plugins (MIT).
