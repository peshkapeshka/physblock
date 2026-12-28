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
pub(crate) const HONEY: Float = Float(12);
/// client.fluidFogSettings.chocolate
pub(crate) const CHOCOLATE: Float = Float(13);
/// client.goggleOverlay.overlayOffsetX
pub(crate) const OVERLAY_OFFSET_X: Int = Int(14);
/// client.goggleOverlay.overlayOffsetY
pub(crate) const OVERLAY_OFFSET_Y: Int = Int(15);
/// client.goggleOverlay.customColorsOverlay
pub(crate) const CUSTOM_COLORS_OVERLAY: Bool = Bool(16);
/// client.goggleOverlay.customBackgroundOverlay
pub(crate) const CUSTOM_BACKGROUND_OVERLAY: Int = Int(17);
/// client.goggleOverlay.customBorderTopOverlay
pub(crate) const CUSTOM_BORDER_TOP_OVERLAY: Int = Int(18);
/// client.goggleOverlay.customBorderBotOverlay
pub(crate) const CUSTOM_BORDER_BOT_OVERLAY: Int = Int(19);
/// client.sound.enableAmbientSounds
pub(crate) const ENABLE_AMBIENT_SOUNDS: Bool = Bool(20);
/// client.sound.ambientVolumeCap
pub(crate) const AMBIENT_VOLUME_CAP: Float = Float(21);
/// client.recipeViewerIntegration.syncRecipeViewerSearch
pub(crate) const SYNC_RECIPE_VIEWER_SEARCH: Enum = Enum(22);
/// client.trains.mountedZoomMultiplier
pub(crate) const MOUNTED_ZOOM_MULTIPLIER: Float = Float(23);
/// client.trains.showTrackGraphOnF3
pub(crate) const SHOW_TRACK_GRAPH_ON_F3: Bool = Bool(24);
/// client.trains.showExtendedTrackGraphOnF3
pub(crate) const SHOW_EXTENDED_TRACK_GRAPH_ON_F3: Bool = Bool(25);
/// client.trains.showTrainMapOverlay
pub(crate) const SHOW_TRAIN_MAP_OVERLAY: Bool = Bool(26);
/// client.trains.trainMapColorTheme
pub(crate) const TRAIN_MAP_COLOR_THEME: Enum = Enum(27);
/// client.simulated.items.displayProperties
pub(crate) const SIM_DISPLAY_PROPERTIES: Enum = Enum(28);
/// worldgen.disableWorldGen
pub(crate) const DISABLE_WORLD_GEN: Bool = Bool(33);
/// infrastructure.tickrateSyncTimer
pub(crate) const TICKRATE_SYNC_TIMER: Int = Int(34);
/// recipes.bulkPressing
pub(crate) const BULK_PRESSING: Bool = Bool(35);
/// recipes.bulkCutting
pub(crate) const BULK_CUTTING: Bool = Bool(36);
/// recipes.allowBrewingInMixer
pub(crate) const ALLOW_BREWING_IN_MIXER: Bool = Bool(37);
/// recipes.allowShapelessInMixer
pub(crate) const ALLOW_SHAPELESS_IN_MIXER: Bool = Bool(38);
/// recipes.allowShapedSquareInPress
pub(crate) const ALLOW_SHAPED_SQUARE_IN_PRESS: Bool = Bool(39);
/// recipes.allowRegularCraftingInCrafter
pub(crate) const ALLOW_REGULAR_CRAFTING_IN_CRAFTER: Bool = Bool(40);
/// recipes.maxFireworkIngredientsInCrafter
pub(crate) const MAX_FIREWORK_INGREDIENTS_IN_CRAFTER: Int = Int(41);
/// recipes.allowStonecuttingOnSaw
pub(crate) const ALLOW_STONECUTTING_ON_SAW: Bool = Bool(42);
/// recipes.allowCastingBySpout
pub(crate) const ALLOW_CASTING_BY_SPOUT: Bool = Bool(43);
/// recipes.displayLogStrippingRecipes
pub(crate) const DISPLAY_LOG_STRIPPING_RECIPES: Bool = Bool(44);
/// recipes.lightSourceCountForRefinedRadiance
pub(crate) const LIGHT_SOURCE_COUNT_FOR_REFINED_RADIANCE: Int = Int(45);
/// recipes.enableRefinedRadianceRecipe
pub(crate) const ENABLE_REFINED_RADIANCE_RECIPE: Bool = Bool(46);
/// recipes.enableShadowSteelRecipe
pub(crate) const ENABLE_SHADOW_STEEL_RECIPE: Bool = Bool(47);
/// kinetics.disableStress
pub(crate) const DISABLE_STRESS: Bool = Bool(48);
/// kinetics.maxBeltLength
pub(crate) const MAX_BELT_LENGTH: Int = Int(49);
/// kinetics.maxChainConveyorLength
pub(crate) const MAX_CHAIN_CONVEYOR_LENGTH: Int = Int(50);
/// kinetics.maxChainConveyorConnections
pub(crate) const MAX_CHAIN_CONVEYOR_CONNECTIONS: Int = Int(51);
/// kinetics.crushingDamage
pub(crate) const CRUSHING_DAMAGE: Int = Int(52);
/// kinetics.maxRotationSpeed
pub(crate) const MAX_ROTATION_SPEED: Int = Int(53);
/// kinetics.ignoreDeployerAttacks
pub(crate) const IGNORE_DEPLOYER_ATTACKS: Enum = Enum(54);
/// kinetics.kineticValidationFrequency
pub(crate) const KINETIC_VALIDATION_FREQUENCY: Int = Int(55);
/// kinetics.crankHungerMultiplier
pub(crate) const CRANK_HUNGER_MULTIPLIER: Float = Float(56);
/// kinetics.minimumWindmillSails
pub(crate) const MINIMUM_WINDMILL_SAILS: Int = Int(57);
/// kinetics.windmillSailsPerRPM
pub(crate) const WINDMILL_SAILS_PER_RPM: Int = Int(58);
/// kinetics.maxEjectorDistance
pub(crate) const MAX_EJECTOR_DISTANCE: Int = Int(59);
/// kinetics.ejectorScanInterval
pub(crate) const EJECTOR_SCAN_INTERVAL: Int = Int(60);
/// kinetics.encasedFan.fanPushDistance
pub(crate) const FAN_PUSH_DISTANCE: Int = Int(61);
/// kinetics.encasedFan.fanPullDistance
pub(crate) const FAN_PULL_DISTANCE: Int = Int(62);
/// kinetics.encasedFan.fanBlockCheckRate
pub(crate) const FAN_BLOCK_CHECK_RATE: Int = Int(63);
/// kinetics.encasedFan.fanRotationArgmax
pub(crate) const FAN_ROTATION_ARGMAX: Int = Int(64);
/// kinetics.encasedFan.fanProcessingTime
pub(crate) const FAN_PROCESSING_TIME: Int = Int(65);
/// kinetics.contraptions.maxBlocksMoved
pub(crate) const MAX_BLOCKS_MOVED: Int = Int(66);
/// kinetics.contraptions.maxChassisRange
pub(crate) const MAX_CHASSIS_RANGE: Int = Int(67);
/// kinetics.contraptions.maxPistonPoles
pub(crate) const MAX_PISTON_POLES: Int = Int(68);
/// kinetics.contraptions.maxRopeLength
pub(crate) const MAX_ROPE_LENGTH: Int = Int(69);
/// kinetics.contraptions.maxCartCouplingLength
pub(crate) const MAX_CART_COUPLING_LENGTH: Int = Int(70);
/// kinetics.contraptions.rollerFillDepth
pub(crate) const ROLLER_FILL_DEPTH: Int = Int(71);
/// kinetics.contraptions.survivalContraptionPickup
pub(crate) const SURVIVAL_CONTRAPTION_PICKUP: Bool = Bool(72);
/// kinetics.contraptions.movableSpawners
pub(crate) const MOVABLE_SPAWNERS: Enum = Enum(73);
/// kinetics.contraptions.amethystMovement
pub(crate) const AMETHYST_MOVEMENT: Enum = Enum(74);
/// kinetics.contraptions.movableObsidian
pub(crate) const MOVABLE_OBSIDIAN: Enum = Enum(75);
/// kinetics.contraptions.movableReinforcedDeepslate
pub(crate) const MOVABLE_REINFORCED_DEEPSLATE: Enum = Enum(76);
/// kinetics.contraptions.moveItemsToStorage
pub(crate) const MOVE_ITEMS_TO_STORAGE: Bool = Bool(77);
/// kinetics.contraptions.harvestPartiallyGrown
pub(crate) const HARVEST_PARTIALLY_GROWN: Bool = Bool(78);
/// kinetics.contraptions.harvesterReplants
pub(crate) const HARVESTER_REPLANTS: Bool = Bool(79);
/// kinetics.contraptions.minecartContraptionInContainers
pub(crate) const MINECART_CONTRAPTION_IN_CONTAINERS: Bool = Bool(80);
/// kinetics.contraptions.stabiliseStableContraptions
pub(crate) const STABILISE_STABLE_CONTRAPTIONS: Bool = Bool(81);
/// kinetics.contraptions.syncPlayerPickupHitboxWithContraptionHitbox
pub(crate) const SYNC_PLAYER_PICKUP_HITBOX_WITH_CONTRAPTION_HITBOX: Bool = Bool(82);
/// kinetics.contraptions.noDropWhenContraptionReplaceBlocks
pub(crate) const NO_DROP_WHEN_CONTRAPTION_REPLACE_BLOCKS: Bool = Bool(83);
/// kinetics.stats.mediumSpeed
pub(crate) const MEDIUM_SPEED: Float = Float(84);
/// kinetics.stats.fastSpeed
pub(crate) const FAST_SPEED: Float = Float(85);
/// kinetics.stats.mediumStressImpact
pub(crate) const MEDIUM_STRESS_IMPACT: Float = Float(86);
/// kinetics.stats.highStressImpact
pub(crate) const HIGH_STRESS_IMPACT: Float = Float(87);
/// kinetics.stats.mediumCapacity
pub(crate) const MEDIUM_CAPACITY: Float = Float(88);
/// kinetics.stats.highCapacity
pub(crate) const HIGH_CAPACITY: Float = Float(89);
/// fluids.fluidTankCapacity
pub(crate) const FLUID_TANK_CAPACITY: Int = Int(138);
/// fluids.fluidTankMaxHeight
pub(crate) const FLUID_TANK_MAX_HEIGHT: Int = Int(139);
/// fluids.mechanicalPumpRange
pub(crate) const MECHANICAL_PUMP_RANGE: Int = Int(140);
/// fluids.hosePulleyRange
pub(crate) const HOSE_PULLEY_RANGE: Int = Int(141);
/// fluids.hosePulleyBlockThreshold
pub(crate) const HOSE_PULLEY_BLOCK_THRESHOLD: Int = Int(142);
/// fluids.fillInfinite
pub(crate) const FILL_INFINITE: Bool = Bool(143);
/// fluids.bottomlessFluidMode
pub(crate) const BOTTOMLESS_FLUID_MODE: Enum = Enum(144);
/// fluids.fluidFillPlaceFluidSourceBlocks
pub(crate) const FLUID_FILL_PLACE_FLUID_SOURCE_BLOCKS: Bool = Bool(145);
/// fluids.pipesPlaceFluidSourceBlocks
pub(crate) const PIPES_PLACE_FLUID_SOURCE_BLOCKS: Bool = Bool(146);
/// logistics.defaultExtractionTimer
pub(crate) const DEFAULT_EXTRACTION_TIMER: Int = Int(147);
/// logistics.psiTimeout
pub(crate) const PSI_TIMEOUT: Int = Int(148);
/// logistics.mechanicalArmRange
pub(crate) const MECHANICAL_ARM_RANGE: Int = Int(149);
/// logistics.packagePortRange
pub(crate) const PACKAGE_PORT_RANGE: Int = Int(150);
/// logistics.linkRange
pub(crate) const LINK_RANGE: Int = Int(151);
/// logistics.displayLinkRange
pub(crate) const DISPLAY_LINK_RANGE: Int = Int(152);
/// logistics.vaultCapacity
pub(crate) const VAULT_CAPACITY: Int = Int(153);
/// logistics.chainConveyorCapacity
pub(crate) const CHAIN_CONVEYOR_CAPACITY: Int = Int(154);
/// logistics.brassTunnelTimer
pub(crate) const BRASS_TUNNEL_TIMER: Int = Int(155);
/// logistics.factoryGaugeTimer
pub(crate) const FACTORY_GAUGE_TIMER: Int = Int(156);
/// logistics.seatHostileMobs
pub(crate) const SEAT_HOSTILE_MOBS: Bool = Bool(157);
/// schematics.creativePrintIncludesAir
pub(crate) const CREATIVE_PRINT_INCLUDES_AIR: Bool = Bool(158);
/// schematics.maxSchematics
pub(crate) const MAX_SCHEMATICS: Int = Int(159);
/// schematics.maxTotalSchematicSize
pub(crate) const MAX_TOTAL_SCHEMATIC_SIZE: Int = Int(160);
/// schematics.maxSchematicPacketSize
pub(crate) const MAX_SCHEMATIC_PACKET_SIZE: Int = Int(161);
/// schematics.schematicIdleTimeout
pub(crate) const SCHEMATIC_IDLE_TIMEOUT: Int = Int(162);
/// schematics.schematicannon.schematicannonDelay
pub(crate) const SCHEMATICANNON_DELAY: Int = Int(163);
/// schematics.schematicannon.schematicannonShotsPerGunpowder
pub(crate) const SCHEMATICANNON_SHOTS_PER_GUNPOWDER: Int = Int(164);
/// equipment.maxSymmetryWandRange
pub(crate) const MAX_SYMMETRY_WAND_RANGE: Int = Int(165);
/// equipment.placementAssistRange
pub(crate) const PLACEMENT_ASSIST_RANGE: Int = Int(166);
/// equipment.toolboxRange
pub(crate) const TOOLBOX_RANGE: Int = Int(167);
/// equipment.airInBacktank
pub(crate) const AIR_IN_BACKTANK: Int = Int(168);
/// equipment.enchantedBacktankCapacity
pub(crate) const ENCHANTED_BACKTANK_CAPACITY: Int = Int(169);
/// equipment.maxExtendoGripActions
pub(crate) const MAX_EXTENDO_GRIP_ACTIONS: Int = Int(170);
/// equipment.maxPotatoCannonShots
pub(crate) const MAX_POTATO_CANNON_SHOTS: Int = Int(171);
/// trains.trainsCauseDamage
pub(crate) const TRAINS_CAUSE_DAMAGE: Bool = Bool(172);
/// trains.maxTrackPlacementLength
pub(crate) const MAX_TRACK_PLACEMENT_LENGTH: Int = Int(173);
/// trains.maxAssemblyLength
pub(crate) const MAX_ASSEMBLY_LENGTH: Int = Int(174);
/// trains.maxBogeyCount
pub(crate) const MAX_BOGEY_COUNT: Int = Int(175);
/// trains.manualTrainSpeedModifier
pub(crate) const MANUAL_TRAIN_SPEED_MODIFIER: Float = Float(176);
/// trains.trainStats.trainTopSpeed
pub(crate) const TRAIN_TOP_SPEED: Float = Float(177);
/// trains.trainStats.trainTurningTopSpeed
pub(crate) const TRAIN_TURNING_TOP_SPEED: Float = Float(178);
/// trains.trainStats.trainAcceleration
pub(crate) const TRAIN_ACCELERATION: Float = Float(179);
/// trains.poweredTrainStats.poweredTrainTopSpeed
pub(crate) const POWERED_TRAIN_TOP_SPEED: Float = Float(180);
/// trains.poweredTrainStats.poweredTrainTurningTopSpeed
pub(crate) const POWERED_TRAIN_TURNING_TOP_SPEED: Float = Float(181);
/// trains.poweredTrainStats.poweredTrainAcceleration
pub(crate) const POWERED_TRAIN_ACCELERATION: Float = Float(182);
/// client.hotAirRendering (`AeroClient.enableHotAirRendering`)
pub(crate) const HOT_AIR_RENDERING: Bool = Bool(11);
/// client.simulated.items.physics_staff_scroll_sensitivity
pub(crate) const SIM_PHYSICS_STAFF_SCROLL_SENSITIVITY: Float = Float(29);
/// client.simulated.items.physics_staff_rotate_sensitivity
pub(crate) const SIM_PHYSICS_STAFF_ROTATE_SENSITIVITY: Float = Float(30);
/// client.simulated.block.steering_wheel_x_offset
pub(crate) const SIM_STEERING_WHEEL_X_OFFSET: Int = Int(31);
/// client.simulated.block.steering_wheel_y_offset
pub(crate) const SIM_STEERING_WHEEL_Y_OFFSET: Int = Int(32);
/// aeronautics.physics.recoil_magnitude
pub(crate) const AERO_MOUNTED_POTATO_CANNON_MAGNITUDE: Float = Float(183);
/// aeronautics.physics.propellerBearingThrust
pub(crate) const AERO_PROPELLER_BEARING_THRUST: Float = Float(184);
/// aeronautics.physics.propellerBearingAirflow
pub(crate) const AERO_PROPELLER_BEARING_AIRFLOW_MULT: Float = Float(185);
/// aeronautics.physics.woodenPropellerThrust
pub(crate) const AERO_WOODEN_PROPELLER_THRUST: Float = Float(186);
/// aeronautics.physics.woodenPropellerAirflow
pub(crate) const AERO_WOODEN_PROPELLER_AIRFLOW: Float = Float(187);
/// aeronautics.physics.andesitePropellerThrust
pub(crate) const AERO_ANDESITE_PROPELLER_THRUST: Float = Float(188);
/// aeronautics.physics.andesitePropellerAirflow
pub(crate) const AERO_ANDESITE_PROPELLER_AIRFLOW: Float = Float(189);
/// aeronautics.physics.smartPropellerThrust
pub(crate) const AERO_SMART_PROPELLER_THRUST: Float = Float(190);
/// aeronautics.physics.smartPropellerAirflow
pub(crate) const AERO_SMART_PROPELLER_AIRFLOW: Float = Float(191);
/// aeronautics.physics.hotAirStrength
pub(crate) const AERO_HOT_AIR_STRENGTH: Float = Float(192);
/// aeronautics.physics.steamStrength
pub(crate) const AERO_STEAM_STRENGTH: Float = Float(193);
/// aeronautics.blocks.break_blocks_on_levitite_crystallize
pub(crate) const AERO_BREAK_BLOCKS_ON_CRYSTALLIZE: Bool = Bool(194);
/// aeronautics.blocks.hot_air_burner_max
pub(crate) const AERO_HOT_AIR_BURNER_MAX_HOT_AIR: Int = Int(195);
/// aeronautics.blocks.hot_air_burner_max_range
pub(crate) const AERO_HOT_AIR_BURNER_MAX_RANGE: Int = Int(196);
/// aeronautics.blocks.steam_vent_hot_air_amount
pub(crate) const AERO_STEAM_VENT_MAX_HOT_AIR: Int = Int(197);
/// aeronautics.blocks.steam_vent_max_range
pub(crate) const AERO_STEAM_VENT_MAX_RANGE: Int = Int(198);
/// simulated.assembly.maxBlocksMoved
pub(crate) const SIM_MAX_BLOCKS_MOVED: Int = Int(199);
/// simulated.assembly.honeyGlueRange
pub(crate) const SIM_HONEY_GLUE_RANGE: Int = Int(200);
/// simulated.assembly.mergingGlueRange
pub(crate) const SIM_MERGING_GLUE_RANGE: Float = Float(201);
/// simulated.assembly.maxDisassemblyTicks
pub(crate) const SIM_MAX_DISASSEMBLY_TICKS: Int = Int(202);
/// simulated.assembly.disassemblyDegreeTolerance
pub(crate) const SIM_DISASSEMBLY_DEGREE_TOLERANCE: Float = Float(203);
/// simulated.assembly.disassemblyMaxVelocity
pub(crate) const SIM_DISASSEMBLY_MAX_VELOCITY: Float = Float(204);
/// simulated.assembly.disassemblyMaxAngularVelocity
pub(crate) const SIM_DISASSEMBLY_MAX_ANGULAR_VELOCITY: Float = Float(205);
/// simulated.assembly.disallowMidAirDisassembly
pub(crate) const SIM_DISALLOW_MID_AIR_DISASSEMBLY: Bool = Bool(206);
/// simulated.assembly.Primary Disassembly
pub(crate) const SIM_PRIMARY_DISASSEMBLY: Bool = Bool(207);
/// simulated.physics.redstoneMagnetStrength
pub(crate) const SIM_REDSTONE_MAGNET_STRENGTH: Float = Float(208);
/// simulated.physics.dockingConnectorStrength
pub(crate) const SIM_DOCKING_CONNECTOR_STRENGTH: Float = Float(209);
/// simulated.physics.redstoneMagnetLinearAccelerationClamping
pub(crate) const SIM_REDSTONE_MAGNET_LINEAR_ACCELERATION_CLAMPING: Float = Float(210);
/// simulated.physics.redstoneMagnetAngularAccelerationClamping
pub(crate) const SIM_REDSTONE_MAGNET_ANGULAR_ACCELERATION_CLAMPING: Float = Float(211);
/// simulated.physics.dockingConnectorLinearAccelerationClamping
pub(crate) const SIM_DOCKING_CONNECTOR_LINEAR_ACCELERATION_CLAMPING: Float = Float(212);
/// simulated.physics.dockingConnectorAngularAccelerationClamping
pub(crate) const SIM_DOCKING_CONNECTOR_ANGULAR_ACCELERATION_CLAMPING: Float = Float(213);
/// simulated.physics.swivel_stiffness
pub(crate) const SIM_SWIVEL_BEARING_STIFFNESS: Float = Float(214);
/// simulated.physics.swivel_friction
pub(crate) const SIM_SWIVEL_BEARING_FRICTION: Float = Float(215);
/// simulated.physics.swivel_damping
pub(crate) const SIM_SWIVEL_BEARING_DAMPING: Float = Float(216);
/// simulated.physics.docking_connector_angle
pub(crate) const SIM_DOCKING_CONNECTOR_ANGLE_TOLERANCE: Float = Float(217);
/// simulated.physics.docking_connector_distance
pub(crate) const SIM_DOCKING_CONNECTOR_DISTANCE_TOLERANCE: Float = Float(218);
/// simulated.physics.handleMaxForce
pub(crate) const SIM_HANDLE_MAX_FORCE: Float = Float(219);
/// simulated.physics.physics_staff_linear_stiffness
pub(crate) const SIM_PHYSICS_STAFF_LINEAR_STIFFNESS: Float = Float(220);
/// simulated.physics.physics_staff_linear_damping
pub(crate) const SIM_PHYSICS_STAFF_LINEAR_DAMPING: Float = Float(221);
/// simulated.physics.physics_staff_angular_stiffness
pub(crate) const SIM_PHYSICS_STAFF_ANGULAR_STIFFNESS: Float = Float(222);
/// simulated.physics.physics_staff_angular_damping
pub(crate) const SIM_PHYSICS_STAFF_ANGULAR_DAMPING: Float = Float(223);
/// simulated.blocks.optical_sensor_max_range
pub(crate) const SIM_OPTICAL_SENSOR_RANGE: Int = Int(224);
/// simulated.blocks.laser_pointer_max_range
pub(crate) const SIM_LASER_POINTER_RANGE: Int = Int(225);
/// simulated.blocks.max_rope_range
pub(crate) const SIM_MAX_ROPE_RANGE: Float = Float(226);
/// simulated.blocks.max_rope_winch_stretch_allowed
pub(crate) const SIM_MAX_ROPE_STRETCH_ALLOWED: Float = Float(227);
/// simulated.blocks.max_rope_zipline_angle
pub(crate) const SIM_MAX_ROPE_ZIPLINE_ANGLE: Float = Float(228);
/// simulated.blocks.max_swivel_bearing_speed
pub(crate) const SIM_MAX_SWIVEL_BEARING_SPEED: Float = Float(229);
/// simulated.equipment.maxPlungerLauncherShots
pub(crate) const SIM_MAX_PLUNGER_LAUNCHER_SHOTS: Int = Int(230);
/// simulated.equipment.maxPlungerLauncherRange
pub(crate) const SIM_MAX_PLUNGER_LAUNCHER_RANGE: Int = Int(231);
/// offroad.blocks.borehead_bearing_search_radius
pub(crate) const OFFROAD_BOREHEAD_BEARING_SEARCH_RADIUS: Float = Float(232);
/// offroad.blocks.borehead_bearing_stall_recovery_ticks
pub(crate) const OFFROAD_BOREHEAD_BEARING_STALL_RECOVERY_TICKS: Int = Int(233);
/// offroad.blocks.borehead_bearing_stalling_enabled
pub(crate) const OFFROAD_BOREHEAD_BEARING_STALLING_ENABLED: Bool = Bool(234);
/// `rolling_mill_processing_duration` of Create Crafts & Additions.
pub(crate) const CRAFTS_ROLLING_MILL_DURATION: Int = Int(268);
/// `barbed_wire_damage` of Create Crafts & Additions.
pub(crate) const CRAFTS_BARBED_WIRE_DAMAGE: Float = Float(270);
/// `fe_at_max_rpm` of Create Crafts & Additions.
pub(crate) const CRAFTS_FE_AT_MAX_RPM: Int = Int(289);
/// `max_stress` of Create Crafts & Additions.
pub(crate) const CRAFTS_MAX_STRESS: Int = Int(290);
/// `motor_rpm_range` of Create Crafts & Additions.
pub(crate) const CRAFTS_MOTOR_RANGE: Int = Int(291);
/// `motor_min_consumption` of Create Crafts & Additions.
pub(crate) const CRAFTS_MOTOR_LEAST: Int = Int(292);
/// `motor_max_input` of Create Crafts & Additions.
pub(crate) const CRAFTS_MOTOR_IN: Int = Int(293);
/// `motor_capacity` of Create Crafts & Additions.
pub(crate) const CRAFTS_MOTOR_CAPACITY: Int = Int(294);
/// `generator_max_output` of Create Crafts & Additions.
pub(crate) const CRAFTS_ALTERNATOR_OUT: Int = Int(295);
/// `generator_capacity` of Create Crafts & Additions.
pub(crate) const CRAFTS_ALTERNATOR_CAPACITY: Int = Int(296);
/// `generator_efficiency` of Create Crafts & Additions.
pub(crate) const CRAFTS_ALTERNATOR_EFFICIENCY: Float = Float(297);
/// `connector_network_internal_buffer` of Create Crafts & Additions.
pub(crate) const CRAFTS_NETWORK_BUFFER: Int = Int(298);
/// `small_connector_max_input` of Create Crafts & Additions.
pub(crate) const CRAFTS_SMALL_IN: Int = Int(299);
/// `small_connector_max_output` of Create Crafts & Additions.
pub(crate) const CRAFTS_SMALL_OUT: Int = Int(300);
/// `small_connector_wire_length` of Create Crafts & Additions.
pub(crate) const CRAFTS_SMALL_LENGTH: Int = Int(301);
/// `small_light_connector_consumption` of Create Crafts & Additions.
pub(crate) const CRAFTS_LIGHT_USE: Int = Int(302);
/// `large_connector_max_input` of Create Crafts & Additions.
pub(crate) const CRAFTS_LARGE_IN: Int = Int(303);
/// `large_connector_max_output` of Create Crafts & Additions.
pub(crate) const CRAFTS_LARGE_OUT: Int = Int(304);
/// `large_connector_wire_length` of Create Crafts & Additions.
pub(crate) const CRAFTS_LARGE_LENGTH: Int = Int(305);
/// `connector_allow_passive_io` of Create Crafts & Additions.
pub(crate) const CRAFTS_PASSIVE_IO: Bool = Bool(306);
/// fallingTrees.leavesBreakOnTouch
pub(crate) const TREES_SOFT_LEAVES: Bool = Bool(307);
/// fallingTrees.crushEntities
pub(crate) const TREES_CRUSH: Bool = Bool(308);
/// fallingTrees.sneakToKeepStanding
pub(crate) const TREES_SNEAK: Bool = Bool(309);
/// `tesla_coil_max_input` of Create Crafts & Additions.
pub(crate) const CRAFTS_COIL_IN: Int = Int(310);
/// `tesla_coil_charge_rate` of Create Crafts & Additions.
pub(crate) const CRAFTS_COIL_RATE: Int = Int(311);
/// `tesla_coil_recipe_charge_rate` of Create Crafts & Additions.
pub(crate) const CRAFTS_COIL_RECIPE_RATE: Int = Int(312);
/// `tesla_coil_capacity` of Create Crafts & Additions.
pub(crate) const CRAFTS_COIL_CAPACITY: Int = Int(313);
/// `tesla_coil_hurt_energy_required` of Create Crafts & Additions.
pub(crate) const CRAFTS_COIL_HURT_ENERGY: Int = Int(314);
/// `tesla_coil_hurt_range` of Create Crafts & Additions.
pub(crate) const CRAFTS_COIL_RANGE: Int = Int(315);
/// `tesla_coil_hurt_mob` of Create Crafts & Additions.
pub(crate) const CRAFTS_COIL_HURT_MOB: Int = Int(316);
/// `tesla_coil_effect_time_mob` of Create Crafts & Additions.
pub(crate) const CRAFTS_COIL_SHOCK_MOB: Int = Int(317);
/// `tesla_coil_hurt_player` of Create Crafts & Additions.
pub(crate) const CRAFTS_COIL_HURT_PLAYER: Int = Int(318);
/// `tesla_coil_effect_time_player` of Create Crafts & Additions.
pub(crate) const CRAFTS_COIL_SHOCK_PLAYER: Int = Int(319);
/// `tesla_coil_fire_cooldown` of Create Crafts & Additions.
pub(crate) const CRAFTS_COIL_COOLDOWN: Int = Int(320);
/// `accumulator_max_input` of Create Crafts & Additions.
pub(crate) const CRAFTS_ACCUMULATOR_IN: Int = Int(321);
/// `accumulator_max_output` of Create Crafts & Additions.
pub(crate) const CRAFTS_ACCUMULATOR_OUT: Int = Int(322);
/// `accumulator_capacity` of Create Crafts & Additions.
pub(crate) const CRAFTS_ACCUMULATOR_CAPACITY: Int = Int(323);
/// `accumulator_max_height` of Create Crafts & Additions.
pub(crate) const CRAFTS_ACCUMULATOR_HEIGHT: Int = Int(324);
/// `pei_max_input` of Create Crafts & Additions.
pub(crate) const CRAFTS_INTERFACE_IN: Int = Int(325);
/// `pei_max_output` of Create Crafts & Additions.
pub(crate) const CRAFTS_INTERFACE_OUT: Int = Int(326);
/// `pump_rpm_range` of Create Crafts & Additions.
pub(crate) const CRAFTS_PUMP_RANGE: Int = Int(327);
/// `pump_fe_at_max_rpm` of Create Crafts & Additions.
pub(crate) const CRAFTS_PUMP_FE: Int = Int(328);
/// `pump_max_input` of Create Crafts & Additions.
pub(crate) const CRAFTS_PUMP_IN: Int = Int(329);
/// `pump_capacity` of Create Crafts & Additions.
pub(crate) const CRAFTS_PUMP_CAPACITY: Int = Int(330);
/// `liquid_blaze_burner_max_liquid_capacity` of Create Crafts & Additions.
pub(crate) const CRAFTS_LIQUID_BURNER_TANK: Int = Int(333);
/// `liquid_blaze_burner_max_heat_capacity` of Create Crafts & Additions.
pub(crate) const CRAFTS_LIQUID_BURNER_HEAT: Int = Int(334);
/// `rotor_assembly_max_rotors` of Create Crafts & Additions.
pub(crate) const CRAFTS_ROTORS_MOST: Int = Int(336);
/// `rotor_stress` of Create Crafts & Additions.
pub(crate) const CRAFTS_ROTOR_STRESS: Int = Int(337);
/// `motor_terminal_rpm_range` of Create Crafts & Additions.
pub(crate) const CRAFTS_MOTOR_TERMINAL_RANGE: Int = Int(338);
/// `motor_terminal_consumption_ratio` of Create Crafts & Additions.
pub(crate) const CRAFTS_MOTOR_TERMINAL_RATIO: Float = Float(339);
/// `motor_terminal_max_input` of Create Crafts & Additions.
pub(crate) const CRAFTS_MOTOR_TERMINAL_IN: Int = Int(340);
/// `motor_terminal_capacity` of Create Crafts & Additions.
pub(crate) const CRAFTS_MOTOR_TERMINAL_CAPACITY: Int = Int(341);
/// `generator_terminal_efficiency` of Create Crafts & Additions.
pub(crate) const CRAFTS_GENERATOR_TERMINAL_EFFICIENCY: Float = Float(342);
/// `generator_terminal_max_output` of Create Crafts & Additions.
pub(crate) const CRAFTS_GENERATOR_TERMINAL_OUT: Int = Int(343);
/// `generator_terminal_capacity` of Create Crafts & Additions.
pub(crate) const CRAFTS_GENERATOR_TERMINAL_CAPACITY: Int = Int(344);
/// `amulet_effect_enabled` of Create Crafts & Additions.
pub(crate) const CRAFTS_AMULET_WORKS: Bool = Bool(345);
/// `electrum_amulet_charge_rate` of Create Crafts & Additions.
pub(crate) const CRAFTS_AMULET_RATE: Int = Int(346);
/// `capacitor_capacity` of Create Crafts & Additions.
pub(crate) const CRAFTS_CAPACITOR_CAPACITY: Int = Int(347);
/// `capacitor_charge_rate` of Create Crafts & Additions.
pub(crate) const CRAFTS_CAPACITOR_RATE: Int = Int(348);
/// Loconautics: `foundation.enableSableTrains` and what follows it here.
pub(crate) const LOCO_SABLE_TRAINS: Bool = Bool(349);
pub(crate) const LOCO_CREATE_TRAINS: Bool = Bool(350);
pub(crate) const LOCO_MAX_BOGEYS: Int = Int(351);
pub(crate) const LOCO_REFERENCE_MASS: Float = Float(352);
pub(crate) const LOCO_ROLLING_RESISTANCE: Float = Float(353);
pub(crate) const LOCO_DERAIL_AT_END: Bool = Bool(354);
pub(crate) const LOCO_BUFFER_SPEED: Float = Float(355);
/// `enableVanillaCropCrates` of Farmer's Delight.
pub(crate) const FARMERS_VANILLA_CRATES: Bool = Bool(super::at("farmersDelight", "enableVanillaCropCrates"));
/// `cuttingBoardFortuneBonus` of Farmer's Delight.
pub(crate) const FARMERS_FORTUNE_BONUS: Float = Float(super::at("farmersDelight", "cuttingBoardFortuneBonus"));
/// offroad.blocks.borehead_bearing_rotation_divisor
pub(crate) const OFFROAD_BOREHEAD_BEARING_ROTATION_DIVISOR: Float = Float(235);
/// fallingTrees.breakForceMultiplier
pub(crate) const TREES_BREAK_FORCE: Float = Float(272);
/// fallingTrees.explosionForceMultiplier
pub(crate) const TREES_EXPLOSION_FORCE: Float = Float(273);
/// fallingTrees.maxBlocksForTree
pub(crate) const TREES_MAX_TREE: Int = Int(274);
/// fallingTrees.destroyLeaves
pub(crate) const TREES_DESTROY_LEAVES: Bool = Bool(275);
/// fallingTrees.treeFallInCreative
pub(crate) const TREES_IN_CREATIVE: Bool = Bool(276);
/// fallingTrees.treeFallOneBlockBreak
pub(crate) const TREES_ONE_BLOCK_BREAK: Bool = Bool(277);
/// fallingTrees.doCornerDetection
pub(crate) const TREES_CORNERS: Bool = Bool(278);
/// fallingTrees.doDiagonalLeafDetection
pub(crate) const TREES_DIAGONAL_LEAVES: Bool = Bool(279);
/// fallingTrees.doCornerLeafDetection
pub(crate) const TREES_CORNER_LEAVES: Bool = Bool(280);
/// fallingTrees.doDiagonalStemDetection
pub(crate) const TREES_DIAGONAL_STEMS: Bool = Bool(281);
/// fallingTrees.doCornerStemDetection
pub(crate) const TREES_CORNER_STEMS: Bool = Bool(282);
/// fallingTrees.doDiagonalCapDetection
pub(crate) const TREES_DIAGONAL_CAPS: Bool = Bool(283);
/// fallingTrees.doCornerCapDetection
pub(crate) const TREES_CORNER_CAPS: Bool = Bool(284);
/// fallingTrees.doMushroomFall
pub(crate) const TREES_MUSHROOMS: Bool = Bool(285);
/// fallingTrees.doBlockUpdateFallCheck
pub(crate) const TREES_ON_UPDATES: Bool = Bool(286);
/// fallingTrees.alwaysManualLeafDistanceCheck
pub(crate) const TREES_COUNT_LEAVES: Bool = Bool(287);
/// fallingTrees.maxBlocksForMushroom
pub(crate) const TREES_MAX_MUSHROOM: Int = Int(288);

pub(crate) static VALUES: [AtomicU32; SPECS.len()] = super::defaults(SPECS);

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
    Spec { kind: Kind::Client, path: &["client", "hotAirRendering"], ty: Type::Bool(true), comment: &["If the wiggly hot air effect inside of balloons should be rendered"] },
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
    Spec { kind: Kind::Client, path: &["client", "simulated", "items", "displayProperties"], ty: Type::Enum(2, &["ALWAYS", "SHIFT", "GOGGLES", "SHIFT_GOGGLES", "NEVER"]), comment: &["When to display physics properties in block tooltips"] },
    Spec { kind: Kind::Client, path: &["client", "simulated", "items", "physics_staff_scroll_sensitivity"], ty: Type::Float(0.6, 0.0, f32::MAX), comment: &["The sensitivity of scrolling when holding a sub-level with the Creative Physics Staff"] },
    Spec { kind: Kind::Client, path: &["client", "simulated", "items", "physics_staff_rotate_sensitivity"], ty: Type::Float(0.35, 0.0, f32::MAX), comment: &["The sensitivity of rotation when holding a sub-level with the Creative Physics Staff"] },
    Spec { kind: Kind::Client, path: &["client", "simulated", "block", "steering_wheel_x_offset"], ty: Type::Int(0, -1000, 1000), comment: &["Offsets the Steering Wheel GUI on the X axis."] },
    Spec { kind: Kind::Client, path: &["client", "simulated", "block", "steering_wheel_y_offset"], ty: Type::Int(0, -1000, 1000), comment: &["Offsets the Steering Wheel GUI on the Y axis."] },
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
    Spec { kind: Kind::Server, path: &["aeronautics", "physics", "recoil_magnitude"], ty: Type::Float(0.2, 0.0, f32::MAX), comment: &["The recoil magnitude used whenever the Mounted Potato Cannon shoots"] },
    Spec { kind: Kind::Server, path: &["aeronautics", "physics", "propellerBearingThrust"], ty: Type::Float(0.2, 0.0, f32::MAX), comment: &["Thrust scaling for Propeller Bearings"] },
    Spec { kind: Kind::Server, path: &["aeronautics", "physics", "propellerBearingAirflow"], ty: Type::Float(0.05, 0.0, f32::MAX), comment: &["Airflow scaling for Propeller Bearings"] },
    Spec { kind: Kind::Server, path: &["aeronautics", "physics", "woodenPropellerThrust"], ty: Type::Float(1.0, 0.0, f32::MAX), comment: &["Thrust scaling for Wooden Propellers"] },
    Spec { kind: Kind::Server, path: &["aeronautics", "physics", "woodenPropellerAirflow"], ty: Type::Float(0.1, 0.0, f32::MAX), comment: &["Airflow scaling for Wooden Propellers"] },
    Spec { kind: Kind::Server, path: &["aeronautics", "physics", "andesitePropellerThrust"], ty: Type::Float(1.0, 0.0, f32::MAX), comment: &["Thrust scaling for Andesite Propellers"] },
    Spec { kind: Kind::Server, path: &["aeronautics", "physics", "andesitePropellerAirflow"], ty: Type::Float(0.1, 0.0, f32::MAX), comment: &["Airflow scaling for Andesite Propellers"] },
    Spec { kind: Kind::Server, path: &["aeronautics", "physics", "smartPropellerThrust"], ty: Type::Float(1.0, 0.0, f32::MAX), comment: &["Thrust scaling for Smart Propellers"] },
    Spec { kind: Kind::Server, path: &["aeronautics", "physics", "smartPropellerAirflow"], ty: Type::Float(0.1, 0.0, f32::MAX), comment: &["Airflow scaling for Smart Propellers"] },
    Spec { kind: Kind::Server, path: &["aeronautics", "physics", "hotAirStrength"], ty: Type::Float(1.5, 0.0, f32::MAX), comment: &["kpg lifted per cubic meter of Hot Air"] },
    Spec { kind: Kind::Server, path: &["aeronautics", "physics", "steamStrength"], ty: Type::Float(1.5, 0.0, f32::MAX), comment: &["kpg lifted per cubic meter of Steam"] },
    Spec { kind: Kind::Server, path: &["aeronautics", "blocks", "break_blocks_on_levitite_crystallize"], ty: Type::Bool(true), comment: &["If Levitite Blend should break adjacent blocks with the appropriate tag"] },
    Spec { kind: Kind::Server, path: &["aeronautics", "blocks", "hot_air_burner_max"], ty: Type::Int(500, i32::MIN, i32::MAX), comment: &["The maximum hot air a Hot Air Burner can output"] },
    Spec { kind: Kind::Server, path: &["aeronautics", "blocks", "hot_air_burner_max_range"], ty: Type::Int(80, i32::MIN, i32::MAX), comment: &["The maximum distance a Hot Air Burner is allowed to search to find a balloon"] },
    Spec { kind: Kind::Server, path: &["aeronautics", "blocks", "steam_vent_hot_air_amount"], ty: Type::Int(5000, 0, i32::MAX), comment: &["The maximum steam a Steam Vent can output"] },
    Spec { kind: Kind::Server, path: &["aeronautics", "blocks", "steam_vent_max_range"], ty: Type::Int(80, i32::MIN, i32::MAX), comment: &["The maximum distance a Steam Vent is allowed to search to find a balloon"] },
    Spec { kind: Kind::Server, path: &["simulated", "assembly", "maxBlocksMoved"], ty: Type::Int(128000, 1, i32::MAX), comment: &["Maximum amount of blocks in a structure assemble-able by Physics Assemblers, Swivel Bearings, or other means."] },
    Spec { kind: Kind::Server, path: &["simulated", "assembly", "honeyGlueRange"], ty: Type::Int(48, 1, i32::MAX), comment: &["Maximum range in blocks which honey glue may initially be placed"] },
    Spec { kind: Kind::Server, path: &["simulated", "assembly", "mergingGlueRange"], ty: Type::Float(4.0, 0.0, f32::MAX), comment: &["Maximum range in blocks which merging glue may be placed by items such as slime balls"] },
    Spec { kind: Kind::Server, path: &["simulated", "assembly", "maxDisassemblyTicks"], ty: Type::Int(20, 5, i32::MAX), comment: &["The amount of ticks that disassembly alignment is allowed to take before failing."] },
    Spec { kind: Kind::Server, path: &["simulated", "assembly", "disassemblyDegreeTolerance"], ty: Type::Float(4.0, 0.0, f32::MAX), comment: &["The maximum amount of degrees a Simulated Contraption is allowed to be tilted to fully disassemble"] },
    Spec { kind: Kind::Server, path: &["simulated", "assembly", "disassemblyMaxVelocity"], ty: Type::Float(5.0, 0.0, f32::MAX), comment: &["The maximum velocity a Simulated Contraption is allowed to disassemble at in m/s"] },
    Spec { kind: Kind::Server, path: &["simulated", "assembly", "disassemblyMaxAngularVelocity"], ty: Type::Float(std::f32::consts::FRAC_PI_2, 0.0, f32::MAX), comment: &["The maximum angular velocity a Simulated Contraption is allowed to disassemble at in rad/s"] },
    Spec { kind: Kind::Server, path: &["simulated", "assembly", "disallowMidAirDisassembly"], ty: Type::Bool(true), comment: &["Disallow disassembly of Simulated Contraptions in mid-air, requiring them to be within a few chunk sections of terrain"] },
    Spec { kind: Kind::Server, path: &["simulated", "assembly", "Primary Disassembly"], ty: Type::Bool(false), comment: &["Whether only the original Physics Assembler can disassemble the Sub-Level it assembled", "Disabling allows *ALL* Physics Assemblers to disassemble any Sub-Level"] },
    Spec { kind: Kind::Server, path: &["simulated", "physics", "redstoneMagnetStrength"], ty: Type::Float(1000.0, 0.0, f32::MAX), comment: &["The maximum force two magnets will apply towards each other"] },
    Spec { kind: Kind::Server, path: &["simulated", "physics", "dockingConnectorStrength"], ty: Type::Float(1000.0, 0.0, f32::MAX), comment: &["The maximum force two docking connectors will apply towards each other"] },
    Spec { kind: Kind::Server, path: &["simulated", "physics", "redstoneMagnetLinearAccelerationClamping"], ty: Type::Float(500.0, 0.0, f32::MAX), comment: &["Limit for linear acceleration for a magnet pair"] },
    Spec { kind: Kind::Server, path: &["simulated", "physics", "redstoneMagnetAngularAccelerationClamping"], ty: Type::Float(50.0, 0.0, f32::MAX), comment: &["Limit for angular acceleration for a magnet pair"] },
    Spec { kind: Kind::Server, path: &["simulated", "physics", "dockingConnectorLinearAccelerationClamping"], ty: Type::Float(500.0, 0.0, f32::MAX), comment: &["Limit for linear acceleration for a docking connector pair"] },
    Spec { kind: Kind::Server, path: &["simulated", "physics", "dockingConnectorAngularAccelerationClamping"], ty: Type::Float(50.0, 0.0, f32::MAX), comment: &["Limit for angular acceleration for a docking connector pair"] },
    Spec { kind: Kind::Server, path: &["simulated", "physics", "swivel_stiffness"], ty: Type::Float(1600.0, 0.0, f32::MAX), comment: &["The stiffness of locked swivel bearing joints"] },
    Spec { kind: Kind::Server, path: &["simulated", "physics", "swivel_friction"], ty: Type::Float(0.3, 0.0, f32::MAX), comment: &["The friction / damping of unlocked swivel bearing joints"] },
    Spec { kind: Kind::Server, path: &["simulated", "physics", "swivel_damping"], ty: Type::Float(40.0, 0.0, f32::MAX), comment: &["The damping of locked swivel bearing joints"] },
    Spec { kind: Kind::Server, path: &["simulated", "physics", "docking_connector_angle"], ty: Type::Float(20.0, 0.0, 365.0), comment: &["The angle tolerance in degrees for docking connectors to link"] },
    Spec { kind: Kind::Server, path: &["simulated", "physics", "docking_connector_distance"], ty: Type::Float(0.5, 0.0, 4.0), comment: &["The distance tolerance in blocks for docking connectors to link"] },
    Spec { kind: Kind::Server, path: &["simulated", "physics", "handleMaxForce"], ty: Type::Float(120.0, 0.0, f32::MAX), comment: &["The maximum force handles are allowed to apply to the contraption they are attached to"] },
    Spec { kind: Kind::Server, path: &["simulated", "physics", "physics_staff_linear_stiffness"], ty: Type::Float(2650.0, 0.0, f32::MAX), comment: &["The linear stiffness of the joint motors used to hold sub-levels by the Creative Physics Staff"] },
    Spec { kind: Kind::Server, path: &["simulated", "physics", "physics_staff_linear_damping"], ty: Type::Float(125.0, 0.0, f32::MAX), comment: &["The linear damping of the joint motors used to hold sub-levels by the Creative Physics Staff"] },
    Spec { kind: Kind::Server, path: &["simulated", "physics", "physics_staff_angular_stiffness"], ty: Type::Float(10000.0, 0.0, f32::MAX), comment: &["The angular stiffness of the joint motors used to hold sub-levels by the Creative Physics Staff"] },
    Spec { kind: Kind::Server, path: &["simulated", "physics", "physics_staff_angular_damping"], ty: Type::Float(850.0, 0.0, f32::MAX), comment: &["The angular damping of the joint motors used to hold sub-levels by the Creative Physics Staff"] },
    Spec { kind: Kind::Server, path: &["simulated", "blocks", "optical_sensor_max_range"], ty: Type::Int(15, 0, i32::MAX), comment: &["Maximum range for the Optical Sensor"] },
    Spec { kind: Kind::Server, path: &["simulated", "blocks", "laser_pointer_max_range"], ty: Type::Int(100, 0, i32::MAX), comment: &["Maximum range for the Laser Pointer"] },
    Spec { kind: Kind::Server, path: &["simulated", "blocks", "max_rope_range"], ty: Type::Float(40.0, 0.0, 1000.0), comment: &["Maximum range for rope connections"] },
    Spec { kind: Kind::Server, path: &["simulated", "blocks", "max_rope_winch_stretch_allowed"], ty: Type::Float(25.0, 0.0, 100.0), comment: &["Maximum percent the rope mounted on a Rope Winch is allowed to stretch before not accepting input"] },
    Spec { kind: Kind::Server, path: &["simulated", "blocks", "max_rope_zipline_angle"], ty: Type::Float(85.0, 0.0, 90.0), comment: &["Steepest angle at which a rope can be grabbed onto using a wrench in degrees"] },
    Spec { kind: Kind::Server, path: &["simulated", "blocks", "max_swivel_bearing_speed"], ty: Type::Float(96.0, 0.0, 256.0), comment: &["The maximum RPM a Swivel Bearing is allowed to rotate at"] },
    Spec { kind: Kind::Server, path: &["simulated", "equipment", "maxPlungerLauncherShots"], ty: Type::Int(100, 0, i32::MAX), comment: &["Amount of free Plunger Launcher shots provided by one filled Backtank. Set to 0 makes Plunger Launchers unbreakable"] },
    Spec { kind: Kind::Server, path: &["simulated", "equipment", "maxPlungerLauncherRange"], ty: Type::Int(64, 0, i32::MAX), comment: &["The max range that launched plungers can be from each other"] },
    Spec { kind: Kind::Server, path: &["offroad", "blocks", "borehead_bearing_search_radius"], ty: Type::Float(1.5, 0.0, 10.0), comment: &["The block gathering search radius of the borehead bearing"] },
    Spec { kind: Kind::Server, path: &["offroad", "blocks", "borehead_bearing_stall_recovery_ticks"], ty: Type::Int(10, 0, i32::MAX), comment: &["The amount of ticks it takes for the borehead bearing to recover from an item stall"] },
    Spec { kind: Kind::Server, path: &["offroad", "blocks", "borehead_bearing_stalling_enabled"], ty: Type::Bool(true), comment: &["Whether the borehead bearing should stall when it doesn't have enough room to accept a mined block"] },
    Spec { kind: Kind::Server, path: &["offroad", "blocks", "borehead_bearing_rotation_divisor"], ty: Type::Float(4.0, 1.0, f32::MAX), comment: &["The divisor used to determine the max speed of the attached borehead contraption contraption"] },
    Spec { kind: Kind::Server, path: &["aeronautics", "kinetics", "stressValues", "impact", "andesite_propeller"], ty: Type::Stress(4.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["aeronautics", "kinetics", "stressValues", "impact", "gyroscopic_propeller_bearing"], ty: Type::Stress(2.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["aeronautics", "kinetics", "stressValues", "impact", "mounted_potato_cannon"], ty: Type::Stress(2.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["aeronautics", "kinetics", "stressValues", "impact", "propeller_bearing"], ty: Type::Stress(2.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["aeronautics", "kinetics", "stressValues", "impact", "smart_propeller"], ty: Type::Stress(4.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["aeronautics", "kinetics", "stressValues", "impact", "wooden_propeller"], ty: Type::Stress(4.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "impact", "auger_cog"], ty: Type::Stress(0.5), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "impact", "auger_shaft"], ty: Type::Stress(0.5), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "impact", "rope_winch"], ty: Type::Stress(4.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "impact", "swivel_bearing"], ty: Type::Stress(4.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "impact", "torsion_spring"], ty: Type::Stress(16.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "capacity", "black_portable_engine"], ty: Type::Stress(64.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "capacity", "blue_portable_engine"], ty: Type::Stress(64.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "capacity", "brown_portable_engine"], ty: Type::Stress(64.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "capacity", "cyan_portable_engine"], ty: Type::Stress(64.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "capacity", "gray_portable_engine"], ty: Type::Stress(64.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "capacity", "green_portable_engine"], ty: Type::Stress(64.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "capacity", "light_blue_portable_engine"], ty: Type::Stress(64.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "capacity", "light_gray_portable_engine"], ty: Type::Stress(64.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "capacity", "lime_portable_engine"], ty: Type::Stress(64.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "capacity", "magenta_portable_engine"], ty: Type::Stress(64.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "capacity", "orange_portable_engine"], ty: Type::Stress(64.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "capacity", "pink_portable_engine"], ty: Type::Stress(64.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "capacity", "purple_portable_engine"], ty: Type::Stress(64.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "capacity", "red_portable_engine"], ty: Type::Stress(64.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "capacity", "steering_wheel"], ty: Type::Stress(16.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "capacity", "torsion_spring"], ty: Type::Stress(8.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "capacity", "white_portable_engine"], ty: Type::Stress(64.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "capacity", "yellow_portable_engine"], ty: Type::Stress(64.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["offroad", "kinetics", "stressValues", "impact", "borehead_bearing"], ty: Type::Stress(8.0), comment: &[] },
    Spec { kind: Kind::Server, path: &["offroad", "kinetics", "stressValues", "impact", "wheel_mount"], ty: Type::Stress(16.0), comment: &[] },
    Spec { kind: Kind::Common, path: &["addons", "createaddition"], ty: Type::Bool(true), comment: &["Create Crafts & Additions, by MRH"] },
    Spec { kind: Kind::Common, path: &["createaddition", "rolling_mill_processing_duration"], ty: Type::Int(120, 0, 2147483647), comment: &["Rolling Mill duration in ticks."] },
    Spec { kind: Kind::Server, path: &["createaddition", "kinetics", "stressValues", "impact", "rolling_mill"], ty: Type::Stress(8.0), comment: &[] },
    Spec { kind: Kind::Common, path: &["createaddition", "barbed_wire_damage"], ty: Type::Float(2.0, 0.0, f32::MAX), comment: &["Barbed Wire Damage."] },
    Spec { kind: Kind::Common, path: &["addons", "falling_trees"], ty: Type::Bool(true), comment: &["Falling Trees Physics, by Phillip: a felled tree falls as a structure"] },
    Spec { kind: Kind::Common, path: &["fallingTrees", "breakForceMultiplier"], ty: Type::Float(1.0, 0.01, 100.0), comment: &["Multiplier for the force applied when a player or mob breaks a tree"] },
    Spec { kind: Kind::Common, path: &["fallingTrees", "explosionForceMultiplier"], ty: Type::Float(1.0, 0.01, 100.0), comment: &["Multiplier for the force applied when an explosion breaks a tree"] },
    Spec { kind: Kind::Common, path: &["fallingTrees", "maxBlocksForTree"], ty: Type::Int(650, 1, 10000), comment: &["Maximum number of blocks that can be broken in a single tree fall"] },
    Spec { kind: Kind::Common, path: &["fallingTrees", "destroyLeaves"], ty: Type::Bool(false), comment: &["Whether leaves should be destroyed when a tree falls"] },
    Spec { kind: Kind::Common, path: &["fallingTrees", "treeFallInCreative"], ty: Type::Bool(true), comment: &["Whether trees should fall in creative mode (only for breaking them yourself)"] },
    Spec { kind: Kind::Common, path: &["fallingTrees", "treeFallOneBlockBreak"], ty: Type::Bool(false), comment: &["Whether trees should fall when a block is broken, even if it still has ground support"] },
    Spec { kind: Kind::Common, path: &["fallingTrees", "doCornerDetection"], ty: Type::Bool(false), comment: &["Whether to include corners when checking trees"] },
    Spec { kind: Kind::Common, path: &["fallingTrees", "doDiagonalLeafDetection"], ty: Type::Bool(false), comment: &["Whether to include diagonal blocks when checking for leaves, on default trees this is not needed"] },
    Spec { kind: Kind::Common, path: &["fallingTrees", "doCornerLeafDetection"], ty: Type::Bool(false), comment: &["Whether to include corner blocks when checking for leaves, on default trees this is not needed"] },
    Spec { kind: Kind::Common, path: &["fallingTrees", "doDiagonalStemDetection"], ty: Type::Bool(false), comment: &["Whether to include diagonal blocks when checking for stems, on default mushrooms this is not needed"] },
    Spec { kind: Kind::Common, path: &["fallingTrees", "doCornerStemDetection"], ty: Type::Bool(false), comment: &["Whether to include corner blocks when checking for stems, on default mushrooms this is not needed"] },
    Spec { kind: Kind::Common, path: &["fallingTrees", "doDiagonalCapDetection"], ty: Type::Bool(true), comment: &["Whether to include diagonal blocks when checking for caps"] },
    Spec { kind: Kind::Common, path: &["fallingTrees", "doCornerCapDetection"], ty: Type::Bool(false), comment: &["Whether to include corner blocks when checking for caps, on default mushrooms this is not needed"] },
    Spec { kind: Kind::Common, path: &["fallingTrees", "doMushroomFall"], ty: Type::Bool(true), comment: &["Whether mushrooms should fall when broken"] },
    Spec { kind: Kind::Common, path: &["fallingTrees", "doBlockUpdateFallCheck"], ty: Type::Bool(false), comment: &["Whether to check if a tree should fall on block updates. This would allow pistons, fire, and other things to fell trees, but it has a larger performance impact"] },
    Spec { kind: Kind::Common, path: &["fallingTrees", "alwaysManualLeafDistanceCheck"], ty: Type::Bool(false), comment: &["Whether to always check leaf distance manually, this is a lot more expensive to do than the default, but some mods have some weird trees that don't work with the default detection"] },
    Spec { kind: Kind::Common, path: &["fallingTrees", "maxBlocksForMushroom"], ty: Type::Int(200, 1, 10000), comment: &["Maximum number of blocks that can be broken in a single mushroom fall"] },
    Spec { kind: Kind::Common, path: &["createaddition", "general", "fe_at_max_rpm"], ty: Type::Int(480, 0, 2147483647), comment: &["Forge Energy conversion rate (in FE/t at 256 RPM, value is the FE/t generated and consumed is at 256rpm)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "general", "max_stress"], ty: Type::Int(16384, 0, 2147483647), comment: &["Max stress for the Alternator and Electric Motor (in SU at 256 RPM)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "electric_motor", "motor_rpm_range"], ty: Type::Int(256, 1, 2147483647), comment: &["Electric Motor min/max RPM."] },
    Spec { kind: Kind::Common, path: &["createaddition", "electric_motor", "motor_min_consumption"], ty: Type::Int(8, 0, 2147483647), comment: &["Electric Motor minimum required energy consumption in FE/t."] },
    Spec { kind: Kind::Common, path: &["createaddition", "electric_motor", "motor_max_input"], ty: Type::Int(5000, 0, 2147483647), comment: &["Electric Motor max input in FE (Energy transfer not consumption)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "electric_motor", "motor_capacity"], ty: Type::Int(5000, 0, 2147483647), comment: &["Electric Motor internal capacity in FE."] },
    Spec { kind: Kind::Common, path: &["createaddition", "alternator", "generator_max_output"], ty: Type::Int(5000, 0, 2147483647), comment: &["Alternator max input in FE (Energy transfer, not generation)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "alternator", "generator_capacity"], ty: Type::Int(5000, 0, 2147483647), comment: &["Alternator internal capacity in FE."] },
    Spec { kind: Kind::Common, path: &["createaddition", "alternator", "generator_efficiency"], ty: Type::Float(0.75, 0.01, 1.0), comment: &["Alternator efficiency relative to base conversion rate."] },
    Spec { kind: Kind::Common, path: &["createaddition", "wires", "connector_network_internal_buffer"], ty: Type::Int(80000, 80000, 2147483647), comment: &["The maximum stored amount in the connector network internal buffer."] },
    Spec { kind: Kind::Common, path: &["createaddition", "wires", "small_connector_max_input"], ty: Type::Int(1000, 0, 2147483647), comment: &["Small Connector max input in FE/t (Energy transfer)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "wires", "small_connector_max_output"], ty: Type::Int(1000, 0, 2147483647), comment: &["Small Connector max output in FE/t (Energy transfer)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "wires", "small_connector_wire_length"], ty: Type::Int(16, 0, 256), comment: &["Small Connector max wire length in blocks."] },
    Spec { kind: Kind::Common, path: &["createaddition", "wires", "small_light_connector_consumption"], ty: Type::Int(1, 0, 2147483647), comment: &["Small Connector With Light energy consumption in FE/t."] },
    Spec { kind: Kind::Common, path: &["createaddition", "wires", "large_connector_max_input"], ty: Type::Int(5000, 0, 2147483647), comment: &["Large Connector max input in FE/t (Energy transfer)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "wires", "large_connector_max_output"], ty: Type::Int(5000, 0, 2147483647), comment: &["Large Connector max output in FE/t (Energy transfer)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "wires", "large_connector_wire_length"], ty: Type::Int(32, 0, 256), comment: &["Large Connector max wire length in blocks."] },
    Spec { kind: Kind::Common, path: &["createaddition", "wires", "connector_allow_passive_io"], ty: Type::Bool(true), comment: &["Allows blocks attached to a connector to freely pass energy to and from the connector network."] },
    Spec { kind: Kind::Common, path: &["fallingTrees", "leavesBreakOnTouch"], ty: Type::Bool(true), comment: &["Whether the leaves of a felled tree break as soon as they touch something"] },
    Spec { kind: Kind::Common, path: &["fallingTrees", "crushEntities"], ty: Type::Bool(true), comment: &["Whether a falling tree hurts the entities it lands on"] },
    Spec { kind: Kind::Common, path: &["fallingTrees", "sneakToKeepStanding"], ty: Type::Bool(true), comment: &["Whether a tree stays standing when its trunk is cut while sneaking"] },
    Spec { kind: Kind::Common, path: &["createaddition", "tesla_coil", "tesla_coil_max_input"], ty: Type::Int(10000, 0, 2147483647), comment: &["Tesla Coil max input in FE/t (Energy transfer)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "tesla_coil", "tesla_coil_charge_rate"], ty: Type::Int(5000, 0, 2147483647), comment: &["Tesla Coil charge rate in FE/t."] },
    Spec { kind: Kind::Common, path: &["createaddition", "tesla_coil", "tesla_coil_recipe_charge_rate"], ty: Type::Int(2000, 0, 2147483647), comment: &["Tesla Coil charge rate in FE/t for recipes."] },
    Spec { kind: Kind::Common, path: &["createaddition", "tesla_coil", "tesla_coil_capacity"], ty: Type::Int(40000, 0, 2147483647), comment: &["Tesla Coil internal capacity in FE."] },
    Spec { kind: Kind::Common, path: &["createaddition", "tesla_coil", "tesla_coil_hurt_energy_required"], ty: Type::Int(1000, 0, 2147483647), comment: &["Energy consumed when Tesla Coil is fired (in FE)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "tesla_coil", "tesla_coil_hurt_range"], ty: Type::Int(3, 0, 2147483647), comment: &["Hurt range (in blocks/meters)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "tesla_coil", "tesla_coil_hurt_mob"], ty: Type::Int(3, 0, 2147483647), comment: &["Damaged dealt to mobs when Tesla Coil is fired (in half hearts)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "tesla_coil", "tesla_coil_effect_time_mob"], ty: Type::Int(20, 0, 2147483647), comment: &["The duration of the Shocked effect for mobs (in ticks)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "tesla_coil", "tesla_coil_hurt_player"], ty: Type::Int(2, 0, 2147483647), comment: &["Damaged dealt to players when Tesla Coil is fired (in half hearts)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "tesla_coil", "tesla_coil_effect_time_player"], ty: Type::Int(20, 0, 2147483647), comment: &["The duration of the Shocked effect for players (in ticks)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "tesla_coil", "tesla_coil_fire_cooldown"], ty: Type::Int(20, 0, 2147483647), comment: &["Tesla Coil fire interval (in ticks)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "accumulator", "accumulator_max_input"], ty: Type::Int(5000, 0, 2147483647), comment: &["Accumulator max input in FE/t (Energy transfer)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "accumulator", "accumulator_max_output"], ty: Type::Int(5000, 0, 2147483647), comment: &["Accumulator max output in FE/t (Energy transfer)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "accumulator", "accumulator_capacity"], ty: Type::Int(2000000, 0, 2147483647), comment: &["Accumulator internal capacity per block in FE."] },
    Spec { kind: Kind::Common, path: &["createaddition", "accumulator", "accumulator_max_height"], ty: Type::Int(5, 1, 8), comment: &["Accumulator max multiblock height."] },
    Spec { kind: Kind::Common, path: &["createaddition", "portable_energy_interface", "pei_max_input"], ty: Type::Int(5000, 0, 2147483647), comment: &["PEI max input in FE/t (Energy transfer)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "portable_energy_interface", "pei_max_output"], ty: Type::Int(5000, 0, 2147483647), comment: &["PEI max output in FE/t (Energy transfer)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "electric_pump", "pump_rpm_range"], ty: Type::Int(256, 1, 2147483647), comment: &["Electric Pump min/max pump strength (equivalent to the Mechanical Pumps RPM)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "electric_pump", "pump_fe_at_max_rpm"], ty: Type::Int(120, 1, 2147483647), comment: &["Electric Pump energy consumption in FE/t at max pump strength (256)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "electric_pump", "pump_max_input"], ty: Type::Int(5000, 0, 2147483647), comment: &["Electric Pump max input in FE (Energy transfer not consumption)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "electric_pump", "pump_capacity"], ty: Type::Int(5000, 0, 2147483647), comment: &["Electric Pump internal capacity in FE."] },
    Spec { kind: Kind::Common, path: &["addons", "farmersdelight"], ty: Type::Bool(true), comment: &["Farmer's Delight, by vectorwing"] },
    Spec { kind: Kind::Common, path: &["addons", "loconautics"], ty: Type::Bool(true), comment: &["Create: Loconautics, by Lycoris"] },
    Spec { kind: Kind::Common, path: &["createaddition", "liquid_blaze_burner", "liquid_blaze_burner_max_liquid_capacity"], ty: Type::Int(1000, 100, 2147483647), comment: &["Liquid Blaze Burner internal liquid storage capacity (in mB). A value less than 1000 prevents players from refilling with a bucket."] },
    Spec { kind: Kind::Common, path: &["createaddition", "liquid_blaze_burner", "liquid_blaze_burner_max_heat_capacity"], ty: Type::Int(10000, 0, 2147483647), comment: &["Liquid Blaze Burner internal heat capacity (in ticks)."] },
    Spec { kind: Kind::Common, path: &["addons", "jei"], ty: Type::Bool(true), comment: &["Just Enough Items, by mezz"] },
    Spec { kind: Kind::Common, path: &["createaddition", "rotor_assembly", "rotor_assembly_max_rotors"], ty: Type::Int(16, 1, 256), comment: &["Maximum number of Rotors a Motor Terminal or Generator Terminal can use."] },
    Spec { kind: Kind::Common, path: &["createaddition", "rotor_assembly", "rotor_stress"], ty: Type::Int(16384, 0, 2147483647), comment: &["Stress (in SU at 256 RPM) provided/consumed per Rotor with all 8 Stators. Each Stator unlocks 1/8 of this.", "Energy is derived from this using fe_at_max_rpm / max_stress."] },
    Spec { kind: Kind::Common, path: &["createaddition", "rotor_assembly", "motor_terminal_rpm_range"], ty: Type::Int(256, 1, 2147483647), comment: &["Motor Terminal min/max RPM."] },
    Spec { kind: Kind::Common, path: &["createaddition", "rotor_assembly", "motor_terminal_consumption_ratio"], ty: Type::Float(0.9, 0.01, 100.0), comment: &["Motor Terminal energy consumption relative to base conversion rate."] },
    Spec { kind: Kind::Common, path: &["createaddition", "rotor_assembly", "motor_terminal_max_input"], ty: Type::Int(20000, 0, 2147483647), comment: &["Motor Terminal max input in FE (Energy transfer, not consumption)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "rotor_assembly", "motor_terminal_capacity"], ty: Type::Int(40000, 0, 2147483647), comment: &["Motor Terminal internal capacity in FE."] },
    Spec { kind: Kind::Common, path: &["createaddition", "rotor_assembly", "generator_terminal_efficiency"], ty: Type::Float(0.9, 0.01, 1.0), comment: &["Generator Terminal efficiency relative to base conversion rate."] },
    Spec { kind: Kind::Common, path: &["createaddition", "rotor_assembly", "generator_terminal_max_output"], ty: Type::Int(20000, 0, 2147483647), comment: &["Generator Terminal max output in FE (Energy transfer, not generation)."] },
    Spec { kind: Kind::Common, path: &["createaddition", "rotor_assembly", "generator_terminal_capacity"], ty: Type::Int(40000, 0, 2147483647), comment: &["Generator Terminal internal capacity in FE."] },
    Spec { kind: Kind::Common, path: &["createaddition", "misc", "amulet_effect_enabled"], ty: Type::Bool(true), comment: &["If the effects of the amulets should be enabled or not."] },
    Spec { kind: Kind::Common, path: &["createaddition", "misc", "electrum_amulet_charge_rate"], ty: Type::Int(2, 0, 2147483647), comment: &["Passive charge rate of the Electrum Amulet in average FE/t when held in main or offhand."] },
    Spec { kind: Kind::Common, path: &["createaddition", "misc", "capacitor_capacity"], ty: Type::Int(5000, 1, 2147483647), comment: &["Maximum energy the Capacitor item can store in FE."] },
    Spec { kind: Kind::Common, path: &["createaddition", "misc", "capacitor_charge_rate"], ty: Type::Int(500, 1, 2147483647), comment: &["Max FE per transfer operation for the Capacitor item."] },
    Spec { kind: Kind::Server, path: &["loconautics", "foundation", "enableSableTrains"], ty: Type::Bool(true), comment: &["Lets a Station assemble Loconautics physics Trains."] },
    Spec { kind: Kind::Server, path: &["loconautics", "foundation", "enableCreateTrains"], ty: Type::Bool(true), comment: &["Lets a Station assemble regular Create Trains."] },
    Spec { kind: Kind::Server, path: &["loconautics", "train", "maxBogeysPerCarriage"], ty: Type::Int(2, 1, 16), comment: &[] },
    Spec { kind: Kind::Server, path: &["loconautics", "train", "dynamics", "referenceMass"], ty: Type::Float(400.0, 1.0, 1000000.0), comment: &["The consist mass that gets exactly baseAcceleration. Lighter accelerates harder, heavier softer.", "Rolling resistance is weighed against it too."] },
    Spec { kind: Kind::Server, path: &["loconautics", "train", "dynamics", "rollingResistance"], ty: Type::Float(0.6, 0.0, 1000.0), comment: &["How hard a car with no power and no brake slows down on its own.", "Raise it and a shunted car coasts a shorter distance, 0 lets it roll forever.", "Scaled by the car's mass against referenceMass, so a loaded car drags harder."] },
    Spec { kind: Kind::Server, path: &["loconautics", "track", "derailment", "derailAtTrackEnd"], ty: Type::Bool(true), comment: &[] },
    Spec { kind: Kind::Server, path: &["loconautics", "track", "derailment", "bufferStopSpeed"], ty: Type::Float(2.0, 0.0, 100.0), comment: &["A Carriage reaching a track end slower than this, in blocks per second, stops at the end like a Create Train. Faster, it runs off."] },
    Spec { kind: Kind::Common, path: &["farmersDelight", "enableVanillaCropCrates"], ty: Type::Bool(true), comment: &["If enabled, storage crates (3x3) for vanilla crops (similar to Quark and Thermal Cultivation) will become craftable."] },
    Spec { kind: Kind::Common, path: &["farmersDelight", "cuttingBoardFortuneBonus"], ty: Type::Float(0.1, 0.0, 1.0), comment: &["How much (in decimal percentage) should each level of Fortune increase the odds of obtaining rare results on the Cutting Board? Set to 0.0 to disable."] },
    Spec { kind: Kind::Common, path: &["addons", "createdeco"], ty: Type::Bool(true), comment: &["Create Deco, by talrey"] },
    Spec { kind: Kind::Common, path: &["addons", "dndecor"], ty: Type::Bool(true), comment: &["Create: Design n' Decor, by BBB"] },
];

pub(crate) static GROUPS: &[Group] = &[
    Group { kind: Kind::Client, path: &["client"], comment: &["Client-only settings - If you're looking for general settings, look inside your worlds serverconfig folder!"] },
    Group { kind: Kind::Client, path: &["client", "fluidFogSettings"], comment: &["Configure your vision range when submerged in Create's custom fluids"] },
    Group { kind: Kind::Client, path: &["client", "goggleOverlay"], comment: &["Settings for the Goggle Overlay"] },
    Group { kind: Kind::Client, path: &["client", "sound"], comment: &["Sound settings"] },
    Group { kind: Kind::Client, path: &["client", "recipeViewerIntegration"], comment: &["Mod Integration and Recipe Viewer"] },
    Group { kind: Kind::Client, path: &["client", "trains"], comment: &["Railway related settings"] },
    Group { kind: Kind::Client, path: &["client", "simulated"], comment: &["Create Simulated"] },
    Group { kind: Kind::Client, path: &["client", "simulated", "items"], comment: &["Items"] },
    Group { kind: Kind::Client, path: &["client", "simulated", "block"], comment: &["Block"] },
    Group { kind: Kind::Common, path: &["worldgen"], comment: &["Modify Create's impact on your terrain"] },
    Group { kind: Kind::Common, path: &["addons"], comment: &["The other mods in this one. A change needs the world opened again (creative tabs: the game started again)", "Blocks and items of a mod that is off stay in the world"] },
    Group { kind: Kind::Common, path: &["createaddition"], comment: &["Create Crafts & Additions"] },
    Group { kind: Kind::Common, path: &["farmersDelight"], comment: &["Farmer's Delight"] },
    Group { kind: Kind::Common, path: &["fallingTrees"], comment: &["Falling trees. Which blocks count: the block tags of the data pack namespace fallingtrees"] },
    Group { kind: Kind::Common, path: &["createaddition", "general"], comment: &["General Settings"] },
    Group { kind: Kind::Common, path: &["createaddition", "electric_motor"], comment: &["Electric Motor"] },
    Group { kind: Kind::Common, path: &["createaddition", "alternator"], comment: &["Alternator"] },
    Group { kind: Kind::Common, path: &["createaddition", "wires"], comment: &["Wires"] },
    Group { kind: Kind::Common, path: &["createaddition", "tesla_coil"], comment: &["Tesla Coil"] },
    Group { kind: Kind::Common, path: &["createaddition", "accumulator"], comment: &["Accumulator"] },
    Group { kind: Kind::Common, path: &["createaddition", "portable_energy_interface"], comment: &["Portable Energy Interface"] },
    Group { kind: Kind::Common, path: &["createaddition", "electric_pump"], comment: &["Electric Pump"] },
    Group { kind: Kind::Common, path: &["createaddition", "liquid_blaze_burner"], comment: &["Liquid Blaze Burner"] },
    Group { kind: Kind::Common, path: &["createaddition", "rotor_assembly"], comment: &["Rotor Assembly (Motor Terminal / Generator Terminal)"] },
    Group { kind: Kind::Common, path: &["createaddition", "misc"], comment: &["Misc"] },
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
    Group { kind: Kind::Server, path: &["aeronautics"], comment: &["Create Aeronautics"] },
    Group { kind: Kind::Server, path: &["aeronautics", "physics"], comment: &["Physics"] },
    Group { kind: Kind::Server, path: &["aeronautics", "blocks"], comment: &["Blocks"] },
    Group { kind: Kind::Server, path: &["simulated"], comment: &["Create Simulated"] },
    Group { kind: Kind::Server, path: &["simulated", "assembly"], comment: &["Assembly"] },
    Group { kind: Kind::Server, path: &["simulated", "physics"], comment: &["Physics"] },
    Group { kind: Kind::Server, path: &["simulated", "blocks"], comment: &["Blocks"] },
    Group { kind: Kind::Server, path: &["simulated", "equipment"], comment: &["Equipment"] },
    Group { kind: Kind::Server, path: &["offroad"], comment: &["Create Offroad"] },
    Group { kind: Kind::Server, path: &["offroad", "blocks"], comment: &["Blocks"] },
    Group { kind: Kind::Server, path: &["aeronautics", "kinetics"], comment: &["Parameters and abilities of Aeronautics's kinetic mechanisms"] },
    Group { kind: Kind::Server, path: &["aeronautics", "kinetics", "stressValues"], comment: &["Fine tune the kinetic stats of individual components"] },
    Group { kind: Kind::Server, path: &["aeronautics", "kinetics", "stressValues", "impact"], comment: &["[in Stress Units]", "Configure the individual stress impact of mechanical blocks. Note that this cost is doubled for every speed increase it receives."] },
    Group { kind: Kind::Server, path: &["simulated", "kinetics"], comment: &["Parameters and abilities of Simulated's kinetic mechanisms"] },
    Group { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues"], comment: &["Fine tune the kinetic stats of individual components"] },
    Group { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "impact"], comment: &["[in Stress Units]", "Configure the individual stress impact of mechanical blocks. Note that this cost is doubled for every speed increase it receives."] },
    Group { kind: Kind::Server, path: &["simulated", "kinetics", "stressValues", "capacity"], comment: &["[in Stress Units]", "Configure how much stress a source can accommodate for."] },
    Group { kind: Kind::Server, path: &["offroad", "kinetics"], comment: &["Parameters and abilities of Offroad's kinetic mechanisms"] },
    Group { kind: Kind::Server, path: &["offroad", "kinetics", "stressValues"], comment: &["Fine tune the kinetic stats of individual components"] },
    Group { kind: Kind::Server, path: &["offroad", "kinetics", "stressValues", "impact"], comment: &["[in Stress Units]", "Configure the individual stress impact of mechanical blocks. Note that this cost is doubled for every speed increase it receives."] },
    Group { kind: Kind::Server, path: &["createaddition"], comment: &["Create Crafts & Additions"] },
    Group { kind: Kind::Server, path: &["createaddition", "kinetics"], comment: &["Parameters and abilities of its kinetic mechanisms"] },
    Group { kind: Kind::Server, path: &["createaddition", "kinetics", "stressValues"], comment: &["Fine tune the kinetic stats of individual components"] },
    Group { kind: Kind::Server, path: &["createaddition", "kinetics", "stressValues", "impact"], comment: &["[in Stress Units]", "Configure the individual stress impact of mechanical blocks. Note that this cost is doubled for every speed increase it receives."] },
    Group { kind: Kind::Server, path: &["loconautics"], comment: &["Create: Loconautics"] },
    Group { kind: Kind::Server, path: &["loconautics", "foundation"], comment: &[] },
    Group { kind: Kind::Server, path: &["loconautics", "train"], comment: &[] },
    Group { kind: Kind::Server, path: &["loconautics", "train", "dynamics"], comment: &[] },
    Group { kind: Kind::Server, path: &["loconautics", "track"], comment: &[] },
    Group { kind: Kind::Server, path: &["loconautics", "track", "derailment"], comment: &[] },
];
