// Создано tools/gen_config.py из исходников Create 6.0.10 (MIT). Руками не править.
use super::{Bool, Enum, Float, Group, Int, Kind, Spec, Type};
use std::sync::atomic::AtomicU32;

/// client.enableTooltips
pub(crate) const ENABLE_TOOLTIPS: Bool = Bool(0);
/// client.enableOverstressedTooltip
pub(crate) const ENABLE_OVERSTRESSED_TOOLTIP: Bool = Bool(1);
/// client.explainRenderErrors
pub(crate) const EXPLAIN_RENDER_ERRORS: Bool = Bool(2);
/// client.fanParticleDensity
pub(crate) const FAN_PARTICLE_DENSITY: Float = Float(3);
/// client.filterItemRenderDistance
pub(crate) const FILTER_ITEM_RENDER_DISTANCE: Float = Float(4);
/// client.mainMenuConfigButtonRow
pub(crate) const MAIN_MENU_CONFIG_BUTTON_ROW: Int = Int(5);
/// client.mainMenuConfigButtonOffsetX
pub(crate) const MAIN_MENU_CONFIG_BUTTON_OFFSET_X: Int = Int(6);
/// client.ingameMenuConfigButtonRow
pub(crate) const INGAME_MENU_CONFIG_BUTTON_ROW: Int = Int(7);
/// client.ingameMenuConfigButtonOffsetX
pub(crate) const INGAME_MENU_CONFIG_BUTTON_OFFSET_X: Int = Int(8);
/// client.ignoreFabulousWarning
pub(crate) const IGNORE_FABULOUS_WARNING: Bool = Bool(9);
/// client.rotateWhenSeated
pub(crate) const ROTATE_WHEN_SEATED: Bool = Bool(10);
/// client.fluidFogSettings.honey
pub(crate) const HONEY: Float = Float(11);
/// client.fluidFogSettings.chocolate
pub(crate) const CHOCOLATE: Float = Float(12);
/// client.goggleOverlay.overlayOffsetX
pub(crate) const OVERLAY_OFFSET_X: Int = Int(13);
/// client.goggleOverlay.overlayOffsetY
pub(crate) const OVERLAY_OFFSET_Y: Int = Int(14);
/// client.goggleOverlay.customColorsOverlay
pub(crate) const CUSTOM_COLORS_OVERLAY: Bool = Bool(15);
/// client.goggleOverlay.customBackgroundOverlay
pub(crate) const CUSTOM_BACKGROUND_OVERLAY: Int = Int(16);
/// client.goggleOverlay.customBorderTopOverlay
pub(crate) const CUSTOM_BORDER_TOP_OVERLAY: Int = Int(17);
/// client.goggleOverlay.customBorderBotOverlay
pub(crate) const CUSTOM_BORDER_BOT_OVERLAY: Int = Int(18);
/// client.sound.enableAmbientSounds
pub(crate) const ENABLE_AMBIENT_SOUNDS: Bool = Bool(19);
/// client.sound.ambientVolumeCap
pub(crate) const AMBIENT_VOLUME_CAP: Float = Float(20);
/// client.recipeViewerIntegration.syncRecipeViewerSearch
pub(crate) const SYNC_RECIPE_VIEWER_SEARCH: Enum = Enum(21);
/// client.trains.mountedZoomMultiplier
pub(crate) const MOUNTED_ZOOM_MULTIPLIER: Float = Float(22);
/// client.trains.showTrackGraphOnF3
pub(crate) const SHOW_TRACK_GRAPH_ON_F3: Bool = Bool(23);
/// client.trains.showExtendedTrackGraphOnF3
pub(crate) const SHOW_EXTENDED_TRACK_GRAPH_ON_F3: Bool = Bool(24);
/// client.trains.showTrainMapOverlay
pub(crate) const SHOW_TRAIN_MAP_OVERLAY: Bool = Bool(25);
/// client.trains.trainMapColorTheme
pub(crate) const TRAIN_MAP_COLOR_THEME: Enum = Enum(26);
/// worldgen.disableWorldGen
pub(crate) const DISABLE_WORLD_GEN: Bool = Bool(27);
/// infrastructure.tickrateSyncTimer
pub(crate) const TICKRATE_SYNC_TIMER: Int = Int(28);
/// recipes.bulkPressing
pub(crate) const BULK_PRESSING: Bool = Bool(29);
/// recipes.bulkCutting
pub(crate) const BULK_CUTTING: Bool = Bool(30);
/// recipes.allowBrewingInMixer
pub(crate) const ALLOW_BREWING_IN_MIXER: Bool = Bool(31);
/// recipes.allowShapelessInMixer
pub(crate) const ALLOW_SHAPELESS_IN_MIXER: Bool = Bool(32);
/// recipes.allowShapedSquareInPress
pub(crate) const ALLOW_SHAPED_SQUARE_IN_PRESS: Bool = Bool(33);
/// recipes.allowRegularCraftingInCrafter
pub(crate) const ALLOW_REGULAR_CRAFTING_IN_CRAFTER: Bool = Bool(34);
/// recipes.maxFireworkIngredientsInCrafter
pub(crate) const MAX_FIREWORK_INGREDIENTS_IN_CRAFTER: Int = Int(35);
/// recipes.allowStonecuttingOnSaw
pub(crate) const ALLOW_STONECUTTING_ON_SAW: Bool = Bool(36);
/// recipes.allowCastingBySpout
pub(crate) const ALLOW_CASTING_BY_SPOUT: Bool = Bool(37);
/// recipes.displayLogStrippingRecipes
pub(crate) const DISPLAY_LOG_STRIPPING_RECIPES: Bool = Bool(38);
/// recipes.lightSourceCountForRefinedRadiance
pub(crate) const LIGHT_SOURCE_COUNT_FOR_REFINED_RADIANCE: Int = Int(39);
/// recipes.enableRefinedRadianceRecipe
pub(crate) const ENABLE_REFINED_RADIANCE_RECIPE: Bool = Bool(40);
/// recipes.enableShadowSteelRecipe
pub(crate) const ENABLE_SHADOW_STEEL_RECIPE: Bool = Bool(41);
/// kinetics.disableStress
pub(crate) const DISABLE_STRESS: Bool = Bool(42);
/// kinetics.maxBeltLength
pub(crate) const MAX_BELT_LENGTH: Int = Int(43);
/// kinetics.maxChainConveyorLength
pub(crate) const MAX_CHAIN_CONVEYOR_LENGTH: Int = Int(44);
/// kinetics.maxChainConveyorConnections
pub(crate) const MAX_CHAIN_CONVEYOR_CONNECTIONS: Int = Int(45);
/// kinetics.crushingDamage
pub(crate) const CRUSHING_DAMAGE: Int = Int(46);
/// kinetics.maxRotationSpeed
pub(crate) const MAX_ROTATION_SPEED: Int = Int(47);
/// kinetics.ignoreDeployerAttacks
pub(crate) const IGNORE_DEPLOYER_ATTACKS: Enum = Enum(48);
/// kinetics.kineticValidationFrequency
pub(crate) const KINETIC_VALIDATION_FREQUENCY: Int = Int(49);
/// kinetics.crankHungerMultiplier
pub(crate) const CRANK_HUNGER_MULTIPLIER: Float = Float(50);
/// kinetics.minimumWindmillSails
pub(crate) const MINIMUM_WINDMILL_SAILS: Int = Int(51);
/// kinetics.windmillSailsPerRPM
pub(crate) const WINDMILL_SAILS_PER_RPM: Int = Int(52);
/// kinetics.maxEjectorDistance
pub(crate) const MAX_EJECTOR_DISTANCE: Int = Int(53);
/// kinetics.ejectorScanInterval
pub(crate) const EJECTOR_SCAN_INTERVAL: Int = Int(54);
/// kinetics.encasedFan.fanPushDistance
pub(crate) const FAN_PUSH_DISTANCE: Int = Int(55);
/// kinetics.encasedFan.fanPullDistance
pub(crate) const FAN_PULL_DISTANCE: Int = Int(56);
/// kinetics.encasedFan.fanBlockCheckRate
pub(crate) const FAN_BLOCK_CHECK_RATE: Int = Int(57);
/// kinetics.encasedFan.fanRotationArgmax
pub(crate) const FAN_ROTATION_ARGMAX: Int = Int(58);
/// kinetics.encasedFan.fanProcessingTime
pub(crate) const FAN_PROCESSING_TIME: Int = Int(59);
/// kinetics.contraptions.maxBlocksMoved
pub(crate) const MAX_BLOCKS_MOVED: Int = Int(60);
/// kinetics.contraptions.maxChassisRange
pub(crate) const MAX_CHASSIS_RANGE: Int = Int(61);
/// kinetics.contraptions.maxPistonPoles
pub(crate) const MAX_PISTON_POLES: Int = Int(62);
/// kinetics.contraptions.maxRopeLength
pub(crate) const MAX_ROPE_LENGTH: Int = Int(63);
/// kinetics.contraptions.maxCartCouplingLength
pub(crate) const MAX_CART_COUPLING_LENGTH: Int = Int(64);
/// kinetics.contraptions.rollerFillDepth
pub(crate) const ROLLER_FILL_DEPTH: Int = Int(65);
/// kinetics.contraptions.survivalContraptionPickup
pub(crate) const SURVIVAL_CONTRAPTION_PICKUP: Bool = Bool(66);
/// kinetics.contraptions.movableSpawners
pub(crate) const MOVABLE_SPAWNERS: Enum = Enum(67);
/// kinetics.contraptions.amethystMovement
pub(crate) const AMETHYST_MOVEMENT: Enum = Enum(68);
/// kinetics.contraptions.movableObsidian
pub(crate) const MOVABLE_OBSIDIAN: Enum = Enum(69);
/// kinetics.contraptions.movableReinforcedDeepslate
pub(crate) const MOVABLE_REINFORCED_DEEPSLATE: Enum = Enum(70);
/// kinetics.contraptions.moveItemsToStorage
pub(crate) const MOVE_ITEMS_TO_STORAGE: Bool = Bool(71);
/// kinetics.contraptions.harvestPartiallyGrown
pub(crate) const HARVEST_PARTIALLY_GROWN: Bool = Bool(72);
/// kinetics.contraptions.harvesterReplants
pub(crate) const HARVESTER_REPLANTS: Bool = Bool(73);
/// kinetics.contraptions.minecartContraptionInContainers
pub(crate) const MINECART_CONTRAPTION_IN_CONTAINERS: Bool = Bool(74);
/// kinetics.contraptions.stabiliseStableContraptions
pub(crate) const STABILISE_STABLE_CONTRAPTIONS: Bool = Bool(75);
/// kinetics.contraptions.syncPlayerPickupHitboxWithContraptionHitbox
pub(crate) const SYNC_PLAYER_PICKUP_HITBOX_WITH_CONTRAPTION_HITBOX: Bool = Bool(76);
/// kinetics.contraptions.noDropWhenContraptionReplaceBlocks
pub(crate) const NO_DROP_WHEN_CONTRAPTION_REPLACE_BLOCKS: Bool = Bool(77);
/// kinetics.stats.mediumSpeed
pub(crate) const MEDIUM_SPEED: Float = Float(78);
/// kinetics.stats.fastSpeed
pub(crate) const FAST_SPEED: Float = Float(79);
/// kinetics.stats.mediumStressImpact
pub(crate) const MEDIUM_STRESS_IMPACT: Float = Float(80);
/// kinetics.stats.highStressImpact
pub(crate) const HIGH_STRESS_IMPACT: Float = Float(81);
/// kinetics.stats.mediumCapacity
pub(crate) const MEDIUM_CAPACITY: Float = Float(82);
/// kinetics.stats.highCapacity
pub(crate) const HIGH_CAPACITY: Float = Float(83);
/// fluids.fluidTankCapacity
pub(crate) const FLUID_TANK_CAPACITY: Int = Int(132);
/// fluids.fluidTankMaxHeight
pub(crate) const FLUID_TANK_MAX_HEIGHT: Int = Int(133);
/// fluids.mechanicalPumpRange
pub(crate) const MECHANICAL_PUMP_RANGE: Int = Int(134);
/// fluids.hosePulleyRange
pub(crate) const HOSE_PULLEY_RANGE: Int = Int(135);
/// fluids.hosePulleyBlockThreshold
pub(crate) const HOSE_PULLEY_BLOCK_THRESHOLD: Int = Int(136);
/// fluids.fillInfinite
pub(crate) const FILL_INFINITE: Bool = Bool(137);
/// fluids.bottomlessFluidMode
pub(crate) const BOTTOMLESS_FLUID_MODE: Enum = Enum(138);
/// fluids.fluidFillPlaceFluidSourceBlocks
pub(crate) const FLUID_FILL_PLACE_FLUID_SOURCE_BLOCKS: Bool = Bool(139);
/// fluids.pipesPlaceFluidSourceBlocks
pub(crate) const PIPES_PLACE_FLUID_SOURCE_BLOCKS: Bool = Bool(140);
/// logistics.defaultExtractionTimer
pub(crate) const DEFAULT_EXTRACTION_TIMER: Int = Int(141);
/// logistics.psiTimeout
pub(crate) const PSI_TIMEOUT: Int = Int(142);
/// logistics.mechanicalArmRange
pub(crate) const MECHANICAL_ARM_RANGE: Int = Int(143);
/// logistics.packagePortRange
pub(crate) const PACKAGE_PORT_RANGE: Int = Int(144);
/// logistics.linkRange
pub(crate) const LINK_RANGE: Int = Int(145);
/// logistics.displayLinkRange
pub(crate) const DISPLAY_LINK_RANGE: Int = Int(146);
/// logistics.vaultCapacity
pub(crate) const VAULT_CAPACITY: Int = Int(147);
/// logistics.chainConveyorCapacity
pub(crate) const CHAIN_CONVEYOR_CAPACITY: Int = Int(148);
/// logistics.brassTunnelTimer
pub(crate) const BRASS_TUNNEL_TIMER: Int = Int(149);
/// logistics.factoryGaugeTimer
pub(crate) const FACTORY_GAUGE_TIMER: Int = Int(150);
/// logistics.seatHostileMobs
pub(crate) const SEAT_HOSTILE_MOBS: Bool = Bool(151);
/// schematics.creativePrintIncludesAir
pub(crate) const CREATIVE_PRINT_INCLUDES_AIR: Bool = Bool(152);
/// schematics.maxSchematics
pub(crate) const MAX_SCHEMATICS: Int = Int(153);
/// schematics.maxTotalSchematicSize
pub(crate) const MAX_TOTAL_SCHEMATIC_SIZE: Int = Int(154);
/// schematics.maxSchematicPacketSize
pub(crate) const MAX_SCHEMATIC_PACKET_SIZE: Int = Int(155);
/// schematics.schematicIdleTimeout
pub(crate) const SCHEMATIC_IDLE_TIMEOUT: Int = Int(156);
/// schematics.schematicannon.schematicannonDelay
pub(crate) const SCHEMATICANNON_DELAY: Int = Int(157);
/// schematics.schematicannon.schematicannonShotsPerGunpowder
pub(crate) const SCHEMATICANNON_SHOTS_PER_GUNPOWDER: Int = Int(158);
/// equipment.maxSymmetryWandRange
pub(crate) const MAX_SYMMETRY_WAND_RANGE: Int = Int(159);
/// equipment.placementAssistRange
pub(crate) const PLACEMENT_ASSIST_RANGE: Int = Int(160);
/// equipment.toolboxRange
pub(crate) const TOOLBOX_RANGE: Int = Int(161);
/// equipment.airInBacktank
pub(crate) const AIR_IN_BACKTANK: Int = Int(162);
/// equipment.enchantedBacktankCapacity
pub(crate) const ENCHANTED_BACKTANK_CAPACITY: Int = Int(163);
/// equipment.maxExtendoGripActions
pub(crate) const MAX_EXTENDO_GRIP_ACTIONS: Int = Int(164);
/// equipment.maxPotatoCannonShots
pub(crate) const MAX_POTATO_CANNON_SHOTS: Int = Int(165);
/// trains.trainsCauseDamage
pub(crate) const TRAINS_CAUSE_DAMAGE: Bool = Bool(166);
/// trains.maxTrackPlacementLength
pub(crate) const MAX_TRACK_PLACEMENT_LENGTH: Int = Int(167);
/// trains.maxAssemblyLength
pub(crate) const MAX_ASSEMBLY_LENGTH: Int = Int(168);
/// trains.maxBogeyCount
pub(crate) const MAX_BOGEY_COUNT: Int = Int(169);
/// trains.manualTrainSpeedModifier
pub(crate) const MANUAL_TRAIN_SPEED_MODIFIER: Float = Float(170);
/// trains.trainStats.trainTopSpeed
pub(crate) const TRAIN_TOP_SPEED: Float = Float(171);
/// trains.trainStats.trainTurningTopSpeed
pub(crate) const TRAIN_TURNING_TOP_SPEED: Float = Float(172);
/// trains.trainStats.trainAcceleration
pub(crate) const TRAIN_ACCELERATION: Float = Float(173);
/// trains.poweredTrainStats.poweredTrainTopSpeed
pub(crate) const POWERED_TRAIN_TOP_SPEED: Float = Float(174);
/// trains.poweredTrainStats.poweredTrainTurningTopSpeed
pub(crate) const POWERED_TRAIN_TURNING_TOP_SPEED: Float = Float(175);
/// trains.poweredTrainStats.poweredTrainAcceleration
pub(crate) const POWERED_TRAIN_ACCELERATION: Float = Float(176);

pub(crate) static VALUES: [AtomicU32; 177] = [
    AtomicU32::new(1),
    AtomicU32::new(1),
    AtomicU32::new(0),
    AtomicU32::new(0.5f32.to_bits()),
    AtomicU32::new(10.0f32.to_bits()),
    AtomicU32::new(2),
    AtomicU32::new(4294967292),
    AtomicU32::new(3),
    AtomicU32::new(4294967292),
    AtomicU32::new(0),
    AtomicU32::new(1),
    AtomicU32::new(1.0f32.to_bits()),
    AtomicU32::new(1.0f32.to_bits()),
    AtomicU32::new(20),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(4027580432),
    AtomicU32::new(1347420415),
    AtomicU32::new(1344798847),
    AtomicU32::new(1),
    AtomicU32::new(0.1f32.to_bits()),
    AtomicU32::new(0),
    AtomicU32::new(3.0f32.to_bits()),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(1),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(20),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(1),
    AtomicU32::new(1),
    AtomicU32::new(1),
    AtomicU32::new(1),
    AtomicU32::new(9),
    AtomicU32::new(1),
    AtomicU32::new(1),
    AtomicU32::new(1),
    AtomicU32::new(10),
    AtomicU32::new(1),
    AtomicU32::new(1),
    AtomicU32::new(0),
    AtomicU32::new(20),
    AtomicU32::new(32),
    AtomicU32::new(4),
    AtomicU32::new(4),
    AtomicU32::new(256),
    AtomicU32::new(1),
    AtomicU32::new(60),
    AtomicU32::new(0.01f32.to_bits()),
    AtomicU32::new(8),
    AtomicU32::new(8),
    AtomicU32::new(32),
    AtomicU32::new(120),
    AtomicU32::new(20),
    AtomicU32::new(20),
    AtomicU32::new(30),
    AtomicU32::new(256),
    AtomicU32::new(150),
    AtomicU32::new(2048),
    AtomicU32::new(16),
    AtomicU32::new(64),
    AtomicU32::new(384),
    AtomicU32::new(32),
    AtomicU32::new(12),
    AtomicU32::new(1),
    AtomicU32::new(1),
    AtomicU32::new(1),
    AtomicU32::new(2),
    AtomicU32::new(2),
    AtomicU32::new(1),
    AtomicU32::new(0),
    AtomicU32::new(1),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(0),
    AtomicU32::new(30.0f32.to_bits()),
    AtomicU32::new(100.0f32.to_bits()),
    AtomicU32::new(4.0f32.to_bits()),
    AtomicU32::new(8.0f32.to_bits()),
    AtomicU32::new(256.0f32.to_bits()),
    AtomicU32::new(1024.0f32.to_bits()),
    AtomicU32::new(0.0f32.to_bits()),
    AtomicU32::new(0.0f32.to_bits()),
    AtomicU32::new(1.0f32.to_bits()),
    AtomicU32::new(4.0f32.to_bits()),
    AtomicU32::new(0.0f32.to_bits()),
    AtomicU32::new(0.0f32.to_bits()),
    AtomicU32::new(4.0f32.to_bits()),
    AtomicU32::new(8.0f32.to_bits()),
    AtomicU32::new(1.0f32.to_bits()),
    AtomicU32::new(4.0f32.to_bits()),
    AtomicU32::new(0.0f32.to_bits()),
    AtomicU32::new(4.0f32.to_bits()),
    AtomicU32::new(0.0f32.to_bits()),
    AtomicU32::new(2.0f32.to_bits()),
    AtomicU32::new(0.0f32.to_bits()),
    AtomicU32::new(0.0f32.to_bits()),
    AtomicU32::new(0.0f32.to_bits()),
    AtomicU32::new(0.0f32.to_bits()),
    AtomicU32::new(4.0f32.to_bits()),
    AtomicU32::new(0.0f32.to_bits()),
    AtomicU32::new(2.0f32.to_bits()),
    AtomicU32::new(4.0f32.to_bits()),
    AtomicU32::new(2.0f32.to_bits()),
    AtomicU32::new(4.0f32.to_bits()),
    AtomicU32::new(4.0f32.to_bits()),
    AtomicU32::new(4.0f32.to_bits()),
    AtomicU32::new(8.0f32.to_bits()),
    AtomicU32::new(4.0f32.to_bits()),
    AtomicU32::new(4.0f32.to_bits()),
    AtomicU32::new(4.0f32.to_bits()),
    AtomicU32::new(1.0f32.to_bits()),
    AtomicU32::new(4.0f32.to_bits()),
    AtomicU32::new(4.0f32.to_bits()),
    AtomicU32::new(0.0f32.to_bits()),
    AtomicU32::new(0.0f32.to_bits()),
    AtomicU32::new(0.0f32.to_bits()),
    AtomicU32::new(0.0f32.to_bits()),
    AtomicU32::new(4.0f32.to_bits()),
    AtomicU32::new(0.0f32.to_bits()),
    AtomicU32::new(4.0f32.to_bits()),
    AtomicU32::new(2.0f32.to_bits()),
    AtomicU32::new(8.0f32.to_bits()),
    AtomicU32::new(16384.0f32.to_bits()),
    AtomicU32::new(8.0f32.to_bits()),
    AtomicU32::new(128.0f32.to_bits()),
    AtomicU32::new(1024.0f32.to_bits()),
    AtomicU32::new(32.0f32.to_bits()),
    AtomicU32::new(512.0f32.to_bits()),
    AtomicU32::new(8),
    AtomicU32::new(32),
    AtomicU32::new(16),
    AtomicU32::new(128),
    AtomicU32::new(10000),
    AtomicU32::new(0),
    AtomicU32::new(2),
    AtomicU32::new(1),
    AtomicU32::new(1),
    AtomicU32::new(8),
    AtomicU32::new(60),
    AtomicU32::new(5),
    AtomicU32::new(5),
    AtomicU32::new(256),
    AtomicU32::new(64),
    AtomicU32::new(20),
    AtomicU32::new(20),
    AtomicU32::new(10),
    AtomicU32::new(100),
    AtomicU32::new(1),
    AtomicU32::new(0),
    AtomicU32::new(10),
    AtomicU32::new(256),
    AtomicU32::new(1024),
    AtomicU32::new(600),
    AtomicU32::new(10),
    AtomicU32::new(400),
    AtomicU32::new(50),
    AtomicU32::new(12),
    AtomicU32::new(10),
    AtomicU32::new(900),
    AtomicU32::new(300),
    AtomicU32::new(1000),
    AtomicU32::new(200),
    AtomicU32::new(1),
    AtomicU32::new(32),
    AtomicU32::new(128),
    AtomicU32::new(20),
    AtomicU32::new(0.75f32.to_bits()),
    AtomicU32::new(28.0f32.to_bits()),
    AtomicU32::new(14.0f32.to_bits()),
    AtomicU32::new(3.0f32.to_bits()),
    AtomicU32::new(40.0f32.to_bits()),
    AtomicU32::new(20.0f32.to_bits()),
    AtomicU32::new(3.0f32.to_bits()),
];

pub(crate) static SPECS: &[Spec] = &[
    Spec { kind: Kind::Client, path: &["client", "enableTooltips"], ty: Type::Bool(true), comment: &["Show item descriptions on Shift and controls on Ctrl."] },
    Spec { kind: Kind::Client, path: &["client", "enableOverstressedTooltip"], ty: Type::Bool(true), comment: &["Display a tooltip when looking at overstressed components."] },
    Spec { kind: Kind::Client, path: &["client", "explainRenderErrors"], ty: Type::Bool(false), comment: &["Log a stack-trace when rendering issues happen within a moving contraption."] },
    Spec { kind: Kind::Client, path: &["client", "fanParticleDensity"], ty: Type::Float(0.5, 0.0, 1.0), comment: &["Higher density means more spawned particles."] },
    Spec { kind: Kind::Client, path: &["client", "filterItemRenderDistance"], ty: Type::Float(10.0, 1.0, f32::MAX), comment: &["[in Blocks]", "Maximum Distance to the player at which items in Blocks' filter slots will be displayed"] },
    Spec { kind: Kind::Client, path: &["client", "mainMenuConfigButtonRow"], ty: Type::Int(2, 0, 4), comment: &["Choose the menu row that the Create config button appears on in the main menu", "Set to 0 to disable the button altogether"] },
    Spec { kind: Kind::Client, path: &["client", "mainMenuConfigButtonOffsetX"], ty: Type::Int(-4, -2147483648, 2147483647), comment: &["Offset the Create config button in the main menu by this many pixels on the X axis", "The sign (-/+) of this value determines what side of the row the button appears on (left/right)"] },
    Spec { kind: Kind::Client, path: &["client", "ingameMenuConfigButtonRow"], ty: Type::Int(3, 0, 5), comment: &["Choose the menu row that the Create config button appears on in the in-game menu", "Set to 0 to disable the button altogether"] },
    Spec { kind: Kind::Client, path: &["client", "ingameMenuConfigButtonOffsetX"], ty: Type::Int(-4, -2147483648, 2147483647), comment: &["Offset the Create config button in the in-game menu by this many pixels on the X axis", "The sign (-/+) of this value determines what side of the row the button appears on (left/right)"] },
    Spec { kind: Kind::Client, path: &["client", "ignoreFabulousWarning"], ty: Type::Bool(false), comment: &["Setting this to true will prevent Create from sending you a warning when playing with Fabulous graphics enabled"] },
    Spec { kind: Kind::Client, path: &["client", "rotateWhenSeated"], ty: Type::Bool(true), comment: &["Disable to prevent being rotated while seated on a Moving Contraption"] },
    Spec { kind: Kind::Client, path: &["client", "fluidFogSettings", "honey"], ty: Type::Float(1.0, 0.125, 256.0), comment: &["The vision range through honey will be multiplied by this factor"] },
    Spec { kind: Kind::Client, path: &["client", "fluidFogSettings", "chocolate"], ty: Type::Float(1.0, 0.125, 256.0), comment: &["The vision range though chocolate will be multiplied by this factor"] },
    Spec { kind: Kind::Client, path: &["client", "goggleOverlay", "overlayOffsetX"], ty: Type::Int(20, -2147483648, 2147483647), comment: &["Offset the overlay from goggle- and hover- information by this many pixels on the respective axis; Use /create overlay"] },
    Spec { kind: Kind::Client, path: &["client", "goggleOverlay", "overlayOffsetY"], ty: Type::Int(0, -2147483648, 2147483647), comment: &["Offset the overlay from goggle- and hover- information by this many pixels on the respective axis; Use /create overlay"] },
    Spec { kind: Kind::Client, path: &["client", "goggleOverlay", "customColorsOverlay"], ty: Type::Bool(false), comment: &["Enable this to use your custom colors for the Goggle- and Hover- Overlay"] },
    Spec { kind: Kind::Client, path: &["client", "goggleOverlay", "customBackgroundOverlay"], ty: Type::Int(-267386864, -2147483648, 2147483647), comment: &["The custom background color to use for the Goggle- and Hover- Overlays, if enabled", "[in Hex: #AaRrGgBb]", "[@cui:IntDisplay:#]"] },
    Spec { kind: Kind::Client, path: &["client", "goggleOverlay", "customBorderTopOverlay"], ty: Type::Int(1347420415, -2147483648, 2147483647), comment: &["The custom top color of the border gradient to use for the Goggle- and Hover- Overlays, if enabled", "[in Hex: #AaRrGgBb]", "[@cui:IntDisplay:#]"] },
    Spec { kind: Kind::Client, path: &["client", "goggleOverlay", "customBorderBotOverlay"], ty: Type::Int(1344798847, -2147483648, 2147483647), comment: &["The custom bot color of the border gradient to use for the Goggle- and Hover- Overlays, if enabled", "[in Hex: #AaRrGgBb]", "[@cui:IntDisplay:#]"] },
    Spec { kind: Kind::Client, path: &["client", "sound", "enableAmbientSounds"], ty: Type::Bool(true), comment: &["Make cogs rumble and machines clatter."] },
    Spec { kind: Kind::Client, path: &["client", "sound", "ambientVolumeCap"], ty: Type::Float(0.1, 0.0, 1.0), comment: &["Maximum volume modifier of Ambient noise"] },
    Spec { kind: Kind::Client, path: &["client", "recipeViewerIntegration", "syncRecipeViewerSearch"], ty: Type::Enum(0, &["SYNC_BOTH", "SYNC_FROM_JEI", "SYNC_FROM_STOCK_KEEPER", "NONE"]), comment: &["How Recipe Viewer search should interact with Stock Keepers"] },
    Spec { kind: Kind::Client, path: &["client", "trains", "mountedZoomMultiplier"], ty: Type::Float(3.0, 0.0, f32::MAX), comment: &["How far away the Camera should zoom when seated on a train"] },
    Spec { kind: Kind::Client, path: &["client", "trains", "showTrackGraphOnF3"], ty: Type::Bool(false), comment: &["Display nodes and edges of a Railway Network while f3 debug mode is active"] },
    Spec { kind: Kind::Client, path: &["client", "trains", "showExtendedTrackGraphOnF3"], ty: Type::Bool(false), comment: &["Additionally display materials of a Rail Network while f3 debug mode is active"] },
    Spec { kind: Kind::Client, path: &["client", "trains", "showTrainMapOverlay"], ty: Type::Bool(true), comment: &["Display Track Networks and Trains on supported map mods"] },
    Spec { kind: Kind::Client, path: &["client", "trains", "trainMapColorTheme"], ty: Type::Enum(0, &["RED", "GREY", "WHITE"]), comment: &["Track Network Color on maps"] },
    Spec { kind: Kind::Common, path: &["worldgen", "disableWorldGen"], ty: Type::Bool(false), comment: &["Prevents all worldgen added by Create from taking effect"] },
    Spec { kind: Kind::Server, path: &["infrastructure", "tickrateSyncTimer"], ty: Type::Int(20, 5, 2147483647), comment: &["[in Ticks]", "The amount of time a server waits before sending out tickrate synchronization packets.", "These packets help animations to be more accurate when tps is below 20."] },
    Spec { kind: Kind::Server, path: &["recipes", "bulkPressing"], ty: Type::Bool(false), comment: &["Allow the Mechanical Press to process entire stacks at a time."] },
    Spec { kind: Kind::Server, path: &["recipes", "bulkCutting"], ty: Type::Bool(false), comment: &["Allow the Mechanical Saw to process entire stacks at a time."] },
    Spec { kind: Kind::Server, path: &["recipes", "allowBrewingInMixer"], ty: Type::Bool(true), comment: &["Allow supported potions to be brewed by a Mechanical Mixer + Basin."] },
    Spec { kind: Kind::Server, path: &["recipes", "allowShapelessInMixer"], ty: Type::Bool(true), comment: &["Allow any shapeless crafting recipes to be processed by a Mechanical Mixer + Basin."] },
    Spec { kind: Kind::Server, path: &["recipes", "allowShapedSquareInPress"], ty: Type::Bool(true), comment: &["Allow any single-ingredient 2x2 or 3x3 crafting recipes to be processed by a Mechanical Press + Basin."] },
    Spec { kind: Kind::Server, path: &["recipes", "allowRegularCraftingInCrafter"], ty: Type::Bool(true), comment: &["Allow any standard crafting recipes to be processed by Mechanical Crafters."] },
    Spec { kind: Kind::Server, path: &["recipes", "maxFireworkIngredientsInCrafter"], ty: Type::Int(9, 1, 2147483647), comment: &["The Maximum amount of ingredients that can be used to craft Firework Rockets using Mechanical Crafters."] },
    Spec { kind: Kind::Server, path: &["recipes", "allowStonecuttingOnSaw"], ty: Type::Bool(true), comment: &["Allow any stonecutting recipes to be processed by a Mechanical Saw."] },
    Spec { kind: Kind::Server, path: &["recipes", "allowCastingBySpout"], ty: Type::Bool(true), comment: &["Allow Spouts to interact with Casting Tables and Basins from Tinkers' Construct."] },
    Spec { kind: Kind::Server, path: &["recipes", "displayLogStrippingRecipes"], ty: Type::Bool(true), comment: &["Display vanilla Log-stripping interactions in JEI."] },
    Spec { kind: Kind::Server, path: &["recipes", "lightSourceCountForRefinedRadiance"], ty: Type::Int(10, 1, 2147483647), comment: &["The amount of Light sources destroyed before Chromatic Compound turns into Refined Radiance."] },
    Spec { kind: Kind::Server, path: &["recipes", "enableRefinedRadianceRecipe"], ty: Type::Bool(true), comment: &["Allow the standard in-world Refined Radiance recipes."] },
    Spec { kind: Kind::Server, path: &["recipes", "enableShadowSteelRecipe"], ty: Type::Bool(true), comment: &["Allow the standard in-world Shadow Steel recipe."] },
    Spec { kind: Kind::Server, path: &["kinetics", "disableStress"], ty: Type::Bool(false), comment: &["Disable the Stress mechanic altogether."] },
    Spec { kind: Kind::Server, path: &["kinetics", "maxBeltLength"], ty: Type::Int(20, 5, 2147483647), comment: &["Maximum length in blocks of mechanical belts."] },
    Spec { kind: Kind::Server, path: &["kinetics", "maxChainConveyorLength"], ty: Type::Int(32, 5, 2147483647), comment: &["Maximum length in blocks of chain conveyor connections."] },
    Spec { kind: Kind::Server, path: &["kinetics", "maxChainConveyorConnections"], ty: Type::Int(4, 1, 2147483647), comment: &["Maximum amount of connections each chain conveyor can have."] },
    Spec { kind: Kind::Server, path: &["kinetics", "crushingDamage"], ty: Type::Int(4, 0, 2147483647), comment: &["Damage dealt by active Crushing Wheels."] },
    Spec { kind: Kind::Server, path: &["kinetics", "maxRotationSpeed"], ty: Type::Int(256, 64, 2147483647), comment: &["[in Revolutions per Minute]", "Maximum allowed rotation speed for any Kinetic Block."] },
    Spec { kind: Kind::Server, path: &["kinetics", "ignoreDeployerAttacks"], ty: Type::Enum(1, &["ALL", "CREEPERS", "NONE"]), comment: &["Select what mobs should ignore Deployers when attacked by them."] },
    Spec { kind: Kind::Server, path: &["kinetics", "kineticValidationFrequency"], ty: Type::Int(60, 5, 2147483647), comment: &["Game ticks between Kinetic Blocks checking whether their source is still valid."] },
    Spec { kind: Kind::Server, path: &["kinetics", "crankHungerMultiplier"], ty: Type::Float(0.01, 0.0, 1.0), comment: &["multiplier used for calculating exhaustion from speed when a crank is turned."] },
    Spec { kind: Kind::Server, path: &["kinetics", "minimumWindmillSails"], ty: Type::Int(8, 0, 2147483647), comment: &["Amount of sail-type blocks required for a windmill to assemble successfully."] },
    Spec { kind: Kind::Server, path: &["kinetics", "windmillSailsPerRPM"], ty: Type::Int(8, 1, 2147483647), comment: &["Number of sail-type blocks required to increase windmill speed by 1RPM."] },
    Spec { kind: Kind::Server, path: &["kinetics", "maxEjectorDistance"], ty: Type::Int(32, 0, 2147483647), comment: &["Max Distance in blocks a Weighted Ejector can throw"] },
    Spec { kind: Kind::Server, path: &["kinetics", "ejectorScanInterval"], ty: Type::Int(120, 10, 2147483647), comment: &["Time in ticks until the next item launched by an ejector scans blocks for potential collisions"] },
    Spec { kind: Kind::Server, path: &["kinetics", "encasedFan", "fanPushDistance"], ty: Type::Int(20, 5, 2147483647), comment: &["Maximum distance in blocks Fans can push entities."] },
    Spec { kind: Kind::Server, path: &["kinetics", "encasedFan", "fanPullDistance"], ty: Type::Int(20, 5, 2147483647), comment: &["Maximum distance in blocks from where Fans can pull entities."] },
    Spec { kind: Kind::Server, path: &["kinetics", "encasedFan", "fanBlockCheckRate"], ty: Type::Int(30, 10, 2147483647), comment: &["Game ticks between Fans checking for anything blocking their air flow."] },
    Spec { kind: Kind::Server, path: &["kinetics", "encasedFan", "fanRotationArgmax"], ty: Type::Int(256, 64, 2147483647), comment: &["[in Revolutions per Minute]", "Rotation speed at which the maximum stats of fans are reached."] },
    Spec { kind: Kind::Server, path: &["kinetics", "encasedFan", "fanProcessingTime"], ty: Type::Int(150, 0, 2147483647), comment: &["Game ticks required for a Fan-based processing recipe to take effect."] },
    Spec { kind: Kind::Server, path: &["kinetics", "contraptions", "maxBlocksMoved"], ty: Type::Int(2048, 1, 2147483647), comment: &["Maximum amount of blocks in a structure movable by Pistons, Bearings or other means."] },
    Spec { kind: Kind::Server, path: &["kinetics", "contraptions", "maxChassisRange"], ty: Type::Int(16, 1, 2147483647), comment: &["Maximum value of a chassis attachment range."] },
    Spec { kind: Kind::Server, path: &["kinetics", "contraptions", "maxPistonPoles"], ty: Type::Int(64, 1, 2147483647), comment: &["Maximum amount of extension poles behind a Mechanical Piston."] },
    Spec { kind: Kind::Server, path: &["kinetics", "contraptions", "maxRopeLength"], ty: Type::Int(384, 1, 2147483647), comment: &["Max length of rope available off a Rope Pulley."] },
    Spec { kind: Kind::Server, path: &["kinetics", "contraptions", "maxCartCouplingLength"], ty: Type::Int(32, 1, 2147483647), comment: &["Maximum allowed distance of two coupled minecarts."] },
    Spec { kind: Kind::Server, path: &["kinetics", "contraptions", "rollerFillDepth"], ty: Type::Int(12, 1, 2147483647), comment: &["Maximum depth of blocks filled in using a Mechanical Roller."] },
    Spec { kind: Kind::Server, path: &["kinetics", "contraptions", "survivalContraptionPickup"], ty: Type::Bool(true), comment: &["Whether minecart contraptions can be picked up in survival mode."] },
    Spec { kind: Kind::Server, path: &["kinetics", "contraptions", "movableSpawners"], ty: Type::Enum(1, &["MOVABLE", "NO_PICKUP", "UNMOVABLE"]), comment: &["Configure how Spawner blocks can be moved by contraptions."] },
    Spec { kind: Kind::Server, path: &["kinetics", "contraptions", "amethystMovement"], ty: Type::Enum(1, &["MOVABLE", "NO_PICKUP", "UNMOVABLE"]), comment: &["Configure how Budding Amethyst can be moved by contraptions."] },
    Spec { kind: Kind::Server, path: &["kinetics", "contraptions", "movableObsidian"], ty: Type::Enum(2, &["MOVABLE", "NO_PICKUP", "UNMOVABLE"]), comment: &["Configure how Obsidian blocks can be moved by contraptions."] },
    Spec { kind: Kind::Server, path: &["kinetics", "contraptions", "movableReinforcedDeepslate"], ty: Type::Enum(2, &["MOVABLE", "NO_PICKUP", "UNMOVABLE"]), comment: &["Configure how Reinforced Deepslate blocks can be moved by contraptions."] },
    Spec { kind: Kind::Server, path: &["kinetics", "contraptions", "moveItemsToStorage"], ty: Type::Bool(true), comment: &["Whether items mined or harvested by contraptions should be placed in their mounted storage."] },
    Spec { kind: Kind::Server, path: &["kinetics", "contraptions", "harvestPartiallyGrown"], ty: Type::Bool(false), comment: &["Whether harvesters should break crops that aren't fully grown."] },
    Spec { kind: Kind::Server, path: &["kinetics", "contraptions", "harvesterReplants"], ty: Type::Bool(true), comment: &["Whether harvesters should replant crops after harvesting."] },
    Spec { kind: Kind::Server, path: &["kinetics", "contraptions", "minecartContraptionInContainers"], ty: Type::Bool(false), comment: &["Whether minecart contraptions can be placed into container items."] },
    Spec { kind: Kind::Server, path: &["kinetics", "contraptions", "stabiliseStableContraptions"], ty: Type::Bool(false), comment: &["Whether stabilised bearings create a separated entity even on non-rotating contraptions.", "[Technical]"] },
    Spec { kind: Kind::Server, path: &["kinetics", "contraptions", "syncPlayerPickupHitboxWithContraptionHitbox"], ty: Type::Bool(false), comment: &["Whether the players hitbox should be expanded to the size of the contraption hitbox.", "[Technical]"] },
    Spec { kind: Kind::Server, path: &["kinetics", "contraptions", "noDropWhenContraptionReplaceBlocks"], ty: Type::Bool(false), comment: &["Whether to prevent block dropping when contraption is placed inside in-world blocks."] },
    Spec { kind: Kind::Server, path: &["kinetics", "stats", "mediumSpeed"], ty: Type::Float(30.0, 0.0, 4096.0), comment: &["[in Revolutions per Minute]", "Minimum speed of rotation to be considered 'medium'"] },
    Spec { kind: Kind::Server, path: &["kinetics", "stats", "fastSpeed"], ty: Type::Float(100.0, 0.0, 65535.0), comment: &["[in Revolutions per Minute]", "Minimum speed of rotation to be considered 'fast'"] },
    Spec { kind: Kind::Server, path: &["kinetics", "stats", "mediumStressImpact"], ty: Type::Float(4.0, 0.0, 4096.0), comment: &["[in Stress Units]", "Minimum stress impact to be considered 'medium'"] },
    Spec { kind: Kind::Server, path: &["kinetics", "stats", "highStressImpact"], ty: Type::Float(8.0, 0.0, 65535.0), comment: &["[in Stress Units]", "Minimum stress impact to be considered 'high'"] },
    Spec { kind: Kind::Server, path: &["kinetics", "stats", "mediumCapacity"], ty: Type::Float(256.0, 0.0, 4096.0), comment: &["[in Stress Units]", "Minimum added Capacity by sources to be considered 'medium'"] },
    Spec { kind: Kind::Server, path: &["kinetics", "stats", "highCapacity"], ty: Type::Float(1024.0, 0.0, 65535.0), comment: &["[in Stress Units]", "Minimum added Capacity by sources to be considered 'high'"] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "adjustable_chain_gearshift"], ty: Type::Stress(0.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "belt"], ty: Type::Stress(0.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "chain_conveyor"], ty: Type::Stress(1.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "clockwork_bearing"], ty: Type::Stress(4.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "clutch"], ty: Type::Stress(0.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "cogwheel"], ty: Type::Stress(0.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "copper_backtank"], ty: Type::Stress(4.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "crushing_wheel"], ty: Type::Stress(8.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "cuckoo_clock"], ty: Type::Stress(1.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "deployer"], ty: Type::Stress(4.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "display_board"], ty: Type::Stress(0.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "elevator_pulley"], ty: Type::Stress(4.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "encased_chain_drive"], ty: Type::Stress(0.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "encased_fan"], ty: Type::Stress(2.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "flywheel"], ty: Type::Stress(0.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "gantry_shaft"], ty: Type::Stress(0.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "gearbox"], ty: Type::Stress(0.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "gearshift"], ty: Type::Stress(0.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "hose_pulley"], ty: Type::Stress(4.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "large_cogwheel"], ty: Type::Stress(0.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "mechanical_arm"], ty: Type::Stress(2.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "mechanical_bearing"], ty: Type::Stress(4.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "mechanical_crafter"], ty: Type::Stress(2.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "mechanical_drill"], ty: Type::Stress(4.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "mechanical_mixer"], ty: Type::Stress(4.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "mechanical_piston"], ty: Type::Stress(4.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "mechanical_press"], ty: Type::Stress(8.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "mechanical_pump"], ty: Type::Stress(4.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "mechanical_saw"], ty: Type::Stress(4.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "millstone"], ty: Type::Stress(4.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "mysterious_cuckoo_clock"], ty: Type::Stress(1.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "netherite_backtank"], ty: Type::Stress(4.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "rope_pulley"], ty: Type::Stress(4.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "rotation_speed_controller"], ty: Type::Stress(0.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "sequenced_gearshift"], ty: Type::Stress(0.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "shaft"], ty: Type::Stress(0.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "speedometer"], ty: Type::Stress(0.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "sticky_mechanical_piston"], ty: Type::Stress(4.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "stressometer"], ty: Type::Stress(0.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "turntable"], ty: Type::Stress(4.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact", "weighted_ejector"], ty: Type::Stress(2.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "capacity", "copper_valve_handle"], ty: Type::Stress(8.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "capacity", "creative_motor"], ty: Type::Stress(16384.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "capacity", "hand_crank"], ty: Type::Stress(8.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "capacity", "large_water_wheel"], ty: Type::Stress(128.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "capacity", "steam_engine"], ty: Type::Stress(1024.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "capacity", "water_wheel"], ty: Type::Stress(32.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "capacity", "windmill_bearing"], ty: Type::Stress(512.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["fluids", "fluidTankCapacity"], ty: Type::Int(8, 1, 2147483647), comment: &["[in Buckets]", "The amount of liquid a tank can hold per block."] },
    Spec { kind: Kind::Server, path: &["fluids", "fluidTankMaxHeight"], ty: Type::Int(32, 1, 2147483647), comment: &["[in Blocks]", "The maximum height a fluid tank can reach."] },
    Spec { kind: Kind::Server, path: &["fluids", "mechanicalPumpRange"], ty: Type::Int(16, 1, 2147483647), comment: &["[in Blocks]", "The maximum distance a mechanical pump can push or pull liquids on either side."] },
    Spec { kind: Kind::Server, path: &["fluids", "hosePulleyRange"], ty: Type::Int(128, 1, 2147483647), comment: &["[in Blocks]", "The maximum distance a hose pulley can draw fluid blocks from."] },
    Spec { kind: Kind::Server, path: &["fluids", "hosePulleyBlockThreshold"], ty: Type::Int(10000, -1, 2147483647), comment: &["[in Blocks]", "[-1 to disable this behaviour]", "The minimum amount of fluid blocks the hose pulley needs to find before deeming it an infinite source."] },
    Spec { kind: Kind::Server, path: &["fluids", "fillInfinite"], ty: Type::Bool(false), comment: &["Whether hose pulleys should continue filling up above-threshold sources."] },
    Spec { kind: Kind::Server, path: &["fluids", "bottomlessFluidMode"], ty: Type::Enum(2, &["ALLOW_ALL", "DENY_ALL", "ALLOW_BY_TAG", "DENY_BY_TAG"]), comment: &["Configure which fluids can be drained infinitely."] },
    Spec { kind: Kind::Server, path: &["fluids", "fluidFillPlaceFluidSourceBlocks"], ty: Type::Bool(true), comment: &["Whether hose pulleys should be allowed to place fluid sources."] },
    Spec { kind: Kind::Server, path: &["fluids", "pipesPlaceFluidSourceBlocks"], ty: Type::Bool(true), comment: &["Whether open-ended pipes should be allowed to place fluid sources."] },
    Spec { kind: Kind::Server, path: &["logistics", "defaultExtractionTimer"], ty: Type::Int(8, 1, 2147483647), comment: &["The amount of ticks a funnel waits between item transferrals, when it is not re-activated by redstone."] },
    Spec { kind: Kind::Server, path: &["logistics", "psiTimeout"], ty: Type::Int(60, 1, 2147483647), comment: &["The amount of ticks a portable storage interface waits for transfers until letting contraptions move along."] },
    Spec { kind: Kind::Server, path: &["logistics", "mechanicalArmRange"], ty: Type::Int(5, 1, 2147483647), comment: &["Maximum distance in blocks a Mechanical Arm can reach across."] },
    Spec { kind: Kind::Server, path: &["logistics", "packagePortRange"], ty: Type::Int(5, 1, 2147483647), comment: &["Maximum distance in blocks a Package Port can be placed at from its target."] },
    Spec { kind: Kind::Server, path: &["logistics", "linkRange"], ty: Type::Int(256, 1, 2147483647), comment: &["Maximum possible range in blocks of redstone link connections."] },
    Spec { kind: Kind::Server, path: &["logistics", "displayLinkRange"], ty: Type::Int(64, 1, 2147483647), comment: &["Maximum possible distance in blocks between display links and their target."] },
    Spec { kind: Kind::Server, path: &["logistics", "vaultCapacity"], ty: Type::Int(20, 1, 2048), comment: &["The total amount of stacks a vault can hold per block in size."] },
    Spec { kind: Kind::Server, path: &["logistics", "chainConveyorCapacity"], ty: Type::Int(20, 1, 2147483647), comment: &["The amount of packages a chain conveyor can carry at a time."] },
    Spec { kind: Kind::Server, path: &["logistics", "brassTunnelTimer"], ty: Type::Int(10, 1, 10), comment: &["The amount of ticks a brass tunnel waits between distributions."] },
    Spec { kind: Kind::Server, path: &["logistics", "factoryGaugeTimer"], ty: Type::Int(100, 5, 2147483647), comment: &["The amount of ticks a factory gauge waits between requests."] },
    Spec { kind: Kind::Server, path: &["logistics", "seatHostileMobs"], ty: Type::Bool(true), comment: &["Whether hostile mobs walking near a seat will start riding it."] },
    Spec { kind: Kind::Server, path: &["schematics", "creativePrintIncludesAir"], ty: Type::Bool(false), comment: &["Whether placing a Schematic directly in Creative Mode should replace world blocks with Air"] },
    Spec { kind: Kind::Server, path: &["schematics", "maxSchematics"], ty: Type::Int(10, 1, 2147483647), comment: &["The amount of Schematics a player can upload until previous ones are overwritten."] },
    Spec { kind: Kind::Server, path: &["schematics", "maxTotalSchematicSize"], ty: Type::Int(256, 16, 2147483647), comment: &["[in KiloBytes]", "The maximum allowed file size of uploaded Schematics."] },
    Spec { kind: Kind::Server, path: &["schematics", "maxSchematicPacketSize"], ty: Type::Int(1024, 256, 32767), comment: &["[in Bytes]", "The maximum packet size uploaded Schematics are split into."] },
    Spec { kind: Kind::Server, path: &["schematics", "schematicIdleTimeout"], ty: Type::Int(600, 100, 2147483647), comment: &["Amount of game ticks without new packets arriving until an active schematic upload process is discarded."] },
    Spec { kind: Kind::Server, path: &["schematics", "schematicannon", "schematicannonDelay"], ty: Type::Int(10, 1, 2147483647), comment: &["Amount of game ticks between shots of the cannon. Higher => Slower"] },
    Spec { kind: Kind::Server, path: &["schematics", "schematicannon", "schematicannonShotsPerGunpowder"], ty: Type::Int(400, 1, 2147483647), comment: &["Amount of blocks a Schematicannon can print per Gunpowder item provided."] },
    Spec { kind: Kind::Server, path: &["equipment", "maxSymmetryWandRange"], ty: Type::Int(50, 10, 2147483647), comment: &["The Maximum Distance to an active mirror for the symmetry wand to trigger."] },
    Spec { kind: Kind::Server, path: &["equipment", "placementAssistRange"], ty: Type::Int(12, 3, 2147483647), comment: &["The Maximum Distance a Block placed by Create's placement assist will have to its interaction point."] },
    Spec { kind: Kind::Server, path: &["equipment", "toolboxRange"], ty: Type::Int(10, 1, 2147483647), comment: &["The Maximum Distance at which a Toolbox can interact with Players' Inventories."] },
    Spec { kind: Kind::Server, path: &["equipment", "airInBacktank"], ty: Type::Int(900, 1, 2147483647), comment: &["The Maximum volume of Air that can be stored in a backtank = Seconds of underwater breathing"] },
    Spec { kind: Kind::Server, path: &["equipment", "enchantedBacktankCapacity"], ty: Type::Int(300, 1, 2147483647), comment: &["The volume of Air added by each level of the backtanks Capacity Enchantment"] },
    Spec { kind: Kind::Server, path: &["equipment", "maxExtendoGripActions"], ty: Type::Int(1000, 0, 2147483647), comment: &["Amount of free Extendo Grip actions provided by one filled Copper Backtank. Set to 0 makes Extendo Grips unbreakable"] },
    Spec { kind: Kind::Server, path: &["equipment", "maxPotatoCannonShots"], ty: Type::Int(200, 0, 2147483647), comment: &["Amount of free Potato Cannon shots provided by one filled Copper Backtank. Set to 0 makes Potato Cannons unbreakable"] },
    Spec { kind: Kind::Server, path: &["trains", "trainsCauseDamage"], ty: Type::Bool(true), comment: &["Whether moving Trains can hurt colliding mobs and players."] },
    Spec { kind: Kind::Server, path: &["trains", "maxTrackPlacementLength"], ty: Type::Int(32, 16, 128), comment: &["Maximum length of track that can be placed as one batch or turn."] },
    Spec { kind: Kind::Server, path: &["trains", "maxAssemblyLength"], ty: Type::Int(128, 5, 512), comment: &["Maximum length of a Train Stations' assembly track."] },
    Spec { kind: Kind::Server, path: &["trains", "maxBogeyCount"], ty: Type::Int(20, 1, 200), comment: &["Maximum amount of bogeys assembled as a single Train."] },
    Spec { kind: Kind::Server, path: &["trains", "manualTrainSpeedModifier"], ty: Type::Float(0.75, 0.0, f32::MAX), comment: &["Relative speed of a manually controlled Train compared to a Scheduled one."] },
    Spec { kind: Kind::Server, path: &["trains", "trainStats", "trainTopSpeed"], ty: Type::Float(28.0, 0.0, f32::MAX), comment: &["[in Blocks/Second]", "The top speed of any assembled Train."] },
    Spec { kind: Kind::Server, path: &["trains", "trainStats", "trainTurningTopSpeed"], ty: Type::Float(14.0, 0.0, f32::MAX), comment: &["[in Blocks/Second]", "The top speed of Trains during a turn."] },
    Spec { kind: Kind::Server, path: &["trains", "trainStats", "trainAcceleration"], ty: Type::Float(3.0, 0.0, f32::MAX), comment: &["[in Blocks/Second²]", "The acceleration of any assembled Train."] },
    Spec { kind: Kind::Server, path: &["trains", "poweredTrainStats", "poweredTrainTopSpeed"], ty: Type::Float(40.0, 0.0, f32::MAX), comment: &["[in Blocks/Second]", "The top speed of powered Trains."] },
    Spec { kind: Kind::Server, path: &["trains", "poweredTrainStats", "poweredTrainTurningTopSpeed"], ty: Type::Float(20.0, 0.0, f32::MAX), comment: &["[in Blocks/Second]", "The top speed of powered Trains during a turn."] },
    Spec { kind: Kind::Server, path: &["trains", "poweredTrainStats", "poweredTrainAcceleration"], ty: Type::Float(3.0, 0.0, f32::MAX), comment: &["[in Blocks/Second²]", "The acceleration of powered Trains."] },
];

pub(crate) static GROUPS: &[Group] = &[
    Group { kind: Kind::Client, path: &["client"], comment: &["Client-only settings - If you're looking for general settings, look inside your worlds serverconfig folder!"] },
    Group { kind: Kind::Client, path: &["client", "fluidFogSettings"], comment: &["Configure your vision range when submerged in Create's custom fluids"] },
    Group { kind: Kind::Client, path: &["client", "goggleOverlay"], comment: &["Settings for the Goggle Overlay"] },
    Group { kind: Kind::Client, path: &["client", "sound"], comment: &["Sound settings"] },
    Group { kind: Kind::Client, path: &["client", "recipeViewerIntegration"], comment: &["Mod Integration and Recipe Viewer"] },
    Group { kind: Kind::Client, path: &["client", "trains"], comment: &["Railway related settings"] },
    Group { kind: Kind::Common, path: &["worldgen"], comment: &["Modify Create's impact on your terrain"] },
    Group { kind: Kind::Server, path: &["infrastructure"], comment: &["The Backbone of Create"] },
    Group { kind: Kind::Server, path: &["recipes"], comment: &["Packmakers' control panel for internal recipe compat"] },
    Group { kind: Kind::Server, path: &["kinetics"], comment: &["Parameters and abilities of Create's kinetic mechanisms"] },
    Group { kind: Kind::Server, path: &["kinetics", "encasedFan"], comment: &["Encased Fan"] },
    Group { kind: Kind::Server, path: &["kinetics", "contraptions"], comment: &["Moving Contraptions"] },
    Group { kind: Kind::Server, path: &["kinetics", "stats"], comment: &["Configure speed/capacity levels for requirements and indicators."] },
    Group { kind: Kind::Server, path: &["kinetics", "stressValues", "v2"], comment: &["Fine tune the kinetic stats of individual components"] },
    Group { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "impact"], comment: &["[in Stress Units]", "Configure the individual stress impact of mechanical blocks. Note that this cost is doubled for every speed increase it receives."] },
    Group { kind: Kind::Server, path: &["kinetics", "stressValues", "v2", "capacity"], comment: &["[in Stress Units]", "Configure how much stress a source can accommodate for."] },
    Group { kind: Kind::Server, path: &["fluids"], comment: &["Create's liquid manipulation tools"] },
    Group { kind: Kind::Server, path: &["logistics"], comment: &["Tweaks for logistical components"] },
    Group { kind: Kind::Server, path: &["schematics"], comment: &["Everything related to Schematic tools"] },
    Group { kind: Kind::Server, path: &["schematics", "schematicannon"], comment: &["Schematicannon"] },
    Group { kind: Kind::Server, path: &["equipment"], comment: &["Equipment and gadgets added by Create"] },
    Group { kind: Kind::Server, path: &["trains"], comment: &["Create's builtin Railway systems"] },
    Group { kind: Kind::Server, path: &["trains", "trainStats"], comment: &["Standard Trains"] },
    Group { kind: Kind::Server, path: &["trains", "poweredTrainStats"], comment: &["Powered Trains"] },
];
