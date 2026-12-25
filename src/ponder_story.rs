//! Scene bindings and instruction times from Create 6.0.10-280 MIT:
//! AllCreatePonderScenes and KineticsScenes: shaft relay, shaft encasing,
//! clutch, gearshift, creative motor, hand crank and small cog relay.
//! Deferred reveals and ticks from Ponder 1.0.82 MIT: DisplayWorldSectionInstruction,
//! FadeIntoSceneInstruction, FadeInOutInstruction, RotateCameraInstruction.
use mod_api::{BlockState, ClientHost, Identifier, PackType};
use std::collections::BTreeMap;

pub const RELAYS: &str = "kinetic_relays";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area(pub [i32; 3], pub [i32; 3]);
impl Area {
    pub fn has(self, at: [i32; 3]) -> bool {
        (0..3).all(|i| (self.0[i].min(self.1[i])..=self.0[i].max(self.1[i])).contains(&at[i]))
    }
}

#[derive(Clone, Copy, Debug)]
pub enum Action {
    Show(Area, [i8; 3]),
    Hide(Area, [i8; 3]),
    RotationSpeed([i32; 3], usize, f32),
    RotationSpeedSmall([i32; 3], usize, f32),
    RightItem(u16, [f32; 3], &'static str),
    RotationDirection([i32; 3], usize, f32),
    Spin(Area, f32),
    Set([i32; 3], &'static str),
    Power(Area, bool),
    Redstone([i32; 3]),
    CameraY(f32),
    Speak {
        len: u16,
        key: &'static str,
        at: [f32; 3],
    },
    RightClick {
        len: u16,
        item: &'static str,
        at: [f32; 3],
        down: bool,
    },
    Click {
        len: u16,
        at: [f32; 3],
        sneak: bool,
    },
    Success([i32; 3]),
    DeployerMove([i32; 3], f32, u16),
    Outline(u16, u32, [f32; 3], [f32; 3]),
    Hands(u16, [f32; 3]),
    SneakHands(u16, [f32; 3]),
    Analog(u8),
    StressValue(f32),
    PulseBox(u16),
    PointedRmb(u16,[f32;3],&'static str,crate::ponder::cogcase::Point),
    WirePower([i32; 3], u8),
    Marker,
    Cue {
        len: u16,
        key: &'static str,
        at: [f32; 3],
        tint: Option<u32>,
        keyframe: bool,
    },
}
#[derive(Clone, Copy, Debug)]
pub struct Step(pub u16, pub Action);
pub struct Story {
    pub resource: &'static str,
    pub id: &'static str,
    pub ticks: u16,
    pub steps: &'static [Step],
}
include!("ponder_deployer.generated.rs");
include!("ponder_circuits.generated.rs");
include!("ponder_analog.generated.rs");
include!("ponder_pulse_pair.generated.rs");

pub const SHAFT: &str = "create:shaft";

const fn one(x: i32, y: i32, z: i32) -> Area {
    Area([x, y, z], [x, y, z])
}
const BELOW: [i8; 3] = [0, -1, 0];
const ABOVE: [i8; 3] = [0, 1, 0];
const BASE: Area = Area([0, 0, 0], [63, 0, 63]);
const SHAFTS: Area = Area([0, 1, 2], [5, 0, 2]);
const RAIL: Area = Area([1, 1, 2], [5, 1, 2]);
const GAUGE: Area = one(0, 1, 2);
const WIRE: Area = Area([3, 1, 0], [3, 1, 2]);
const LEVER: Area = Area([3, 1, 0], [3, 1, 1]);
const INPUT: Area = Area([0, 1, 2], [2, 2, 2]);
const DRIVE: Area = Area([0, 1, 2], [5, 1, 2]);
const MOTOR: Area = Area([1, 1, 2], [3, 1, 2]);
const CRANK: Area = one(2, 2, 2);
const CRANK_COLUMN: Area = Area([1, 1, 3], [1, 3, 3]);
const CRANK_ASSEMBLY: Area = Area([0, 1, 0], [5, 4, 5]);
const SOUTH: [i8; 3] = [0, 0, 1];
const fn show(t: u16, x: i32, y: i32, z: i32) -> Step {
    Step(t, Action::Show(one(x, y, z), BELOW))
}
const fn speech(t: u16, len: u16, key: &'static str, at: [f32; 3]) -> Step {
    Step(t, Action::Speak { len, key, at })
}

// KineticsScenes.largeCogAsRelay and the exact cog/large.nbt Speed fields.
// The Lua-free preview depends only on these original local positions, never
// Java NBT's absolute world Source coordinates.
const LARGE_COG_HASH: [u8; 32] = [
    0x96, 0x2c, 0xeb, 0x32, 0x4a, 0xf2, 0xee, 0x60, 0x57, 0xc7, 0xaa, 0xe4, 0xa6, 0xc8, 0xa1, 0x85,
    0x6f, 0x66, 0x48, 0x0f, 0xe3, 0xab, 0x0f, 0xe9, 0xf2, 0xc1, 0x50, 0xd8, 0xa0, 0x4b, 0x41, 0x0a,
];
const LARGE_COG: Story = Story {
    resource: "create:ponder/cog/large.nbt",
    id: "large_cogwheel",
    ticks: 230, // authored clock 190; final 90-tick caption and its fade finish later
    steps: &[
        Step(0, Action::Set([4, 2, 3], "create:large_cogwheel[axis=x]")),
        Step(0, Action::Spin(Area([3, 2, 1], [3, 2, 5]), 16.)),
        Step(0, Action::Spin(Area([3, 0, 3], [3, 1, 3]), 16.)),
        Step(0, Action::Show(Area([1, 0, 1], [5, 0, 5]), ABOVE)),
        Step(5, Action::Show(Area([0, 1, 0], [5, 1, 5]), BELOW)),
        Step(10, Action::Show(one(3, 2, 4), [0, 0, -1])),
        show(15, 3, 2, 5),
        show(15, 3, 2, 3),
        show(20, 3, 2, 2),
        show(25, 3, 2, 1),
        speech(25, 70, "text_1", [3.5, 1.5, 4.5]),
        Step(95, Action::Hide(Area([3, 2, 1], [3, 2, 5]), SOUTH)),
        Step(110, Action::Set([3, 2, 3], "create:shaft[axis=x]")),
        Step(110, Action::Spin(Area([1, 2, 3], [5, 2, 3]), 16.)),
        Step(110, Action::Show(one(4, 2, 3), [-1, 0, 0])),
        show(115, 5, 2, 3),
        show(115, 3, 2, 3),
        show(120, 2, 2, 3),
        show(125, 1, 2, 3),
        speech(130, 90, "text_2", [1., 2.5, 3.5]),
        Step(130, Action::RotationSpeed([3, 1, 3], 1, 16.)),
        Step(130, Action::RotationSpeed([4, 2, 3], 0, 16.)),
    ],
};

// KineticsScenes::gearbox: bounded 37-cell original [6,3,7] template.
// Authored four-port signs are derived from its local SOUTH source, not
// gameplay block entities or absolute Java schematic source coordinates.
const GEARBOX_HASH: [u8; 32] = [
    0x87, 0x2a, 0xa1, 0x63, 0x22, 0x6c, 0x82, 0x5e, 0x36, 0x8b, 0xeb, 0xed, 0x7a, 0x46, 0x9f, 0x74,
    0x41, 0x26, 0x0e, 0x7f, 0x6f, 0x0c, 0xa6, 0x57, 0x0e, 0xd5, 0x97, 0xb1, 0xd7, 0x88, 0x90, 0x9c,
];
const GEARBOX_CENTER: [i32; 3] = [3, 2, 3];
// x negative / positive, z negative / positive.
pub(crate) const GEARBOX_RPM: [(usize, i32, f32); 4] = [(0, -1, -32.), (0, 1, 32.), (2, -1, 32.), (2, 1, -32.)];
const GEARBOX: Story = Story {
    resource: "create:ponder/gearbox.nbt",
    id: "gearbox",
    ticks: 430,
    steps: &[
        Step(0, Action::Spin(Area([1,2,3], [2,2,3]), -32.)),
        Step(0, Action::Spin(Area([4,2,3], [5,2,3]), 32.)),
        Step(0, Action::Spin(Area([3,2,1], [3,2,2]), 32.)),
        Step(0, Action::Spin(Area([3,2,4], [3,2,6]), -32.)),
        Step(0, Action::Show(BASE, ABOVE)),
        Step(0, Action::Show(Area([4,1,6], [3,2,5]), ABOVE)),
        Step(10, Action::Show(one(3,2,4), SOUTH)),
        Step(15, Action::Show(one(4,2,3), [-1,0,0])),
        Step(15, Action::Show(one(5,2,3), [-1,0,0])),
        Step(15, Action::Show(one(2,2,3), [1,0,0])),
        Step(15, Action::Show(one(1,2,3), [1,0,0])),
        Step(20, Action::Show(one(3,2,2), SOUTH)),
        Step(20, Action::Show(one(3,2,1), SOUTH)),
        Step(30, Action::Cue {len:80, key:"text_1", at:[1.,2.5,3.5], tint:Some(0xffff_5d6c), keyframe:false}),
        // Original 3×3 minus the central box; remaining four corners are air.
        Step(110, Action::Hide(one(3,2,4), ABOVE)),
        Step(110, Action::Hide(one(3,2,2), ABOVE)),
        Step(110, Action::Hide(one(2,2,3), ABOVE)),
        Step(110, Action::Hide(one(4,2,3), ABOVE)),
        Step(130, Action::Set([3,2,4], "create:shaft[axis=z]")),
        Step(130, Action::Set([3,2,2], "create:shaft[axis=z]")),
        Step(130, Action::Set([2,2,3], "create:shaft[axis=x]")),
        Step(130, Action::Set([4,2,3], "create:shaft[axis=x]")),
        Step(130, Action::Show(Area([4,2,2], [2,2,4]), BELOW)),
        Step(150, Action::Cue {len:80, key:"text_2", at:[3.5,3.,3.5], tint:Some(0xff8c_ba51), keyframe:true}),
        Step(240, Action::Set([3,2,1], "create:cogwheel[axis=z]")),
        Step(240, Action::Set([1,2,3], "create:cogwheel[axis=x]")),
        Step(250, Action::RotationDirection([3,2,1], 2, 32.)),
        Step(250, Action::RotationDirection([1,2,3], 0, -32.)),
        speech(265, 60, "text_3", [3.,2.5,3.]),
        Step(335, Action::Hide(Area([1,2,3], [2,2,3]), [-1,0,0])),
        Step(335, Action::Hide(Area([4,2,3], [5,2,3]), [1,0,0])),
        Step(335, Action::Set([3,2,5], "create:cogwheel[axis=z]")),
        Step(345, Action::RotationDirection([3,2,1], 2, 32.)),
        Step(345, Action::RotationDirection([3,2,5], 2, -32.)),
        speech(360, 60, "text_4", [3.5,2.5,5.5]),
    ],
};

pub(crate) fn gearbox_center(at: [i32; 3]) -> bool { at == GEARBOX_CENTER }

// KineticsScenes.speedometer -> gauge(builder, util, true), pinned gauges.nbt.
// Java BooleanProperty stores (true,false), StateDefinition.any() is state
// index 0, and GaugeBlock does not override the axis default: facing UP and
// axis_along_first=true turn the shaft around X, consistent with this NBT.
const SPEEDOMETER_HASH: [u8; 32] = [
    0xea, 0xd8, 0xad, 0xc2, 0x19, 0x2a, 0x87, 0xc9, 0xb8, 0x70, 0x31, 0x20, 0xa5, 0xdd, 0xfc, 0x2a,
    0xc4, 0x74, 0xa0, 0xa4, 0x9e, 0xf4, 0xb9, 0xd9, 0x4f, 0x6e, 0xc3, 0x2a, 0x85, 0x05, 0x94, 0xfd,
];
const SPEED_LINE: Area = Area([0,1,3], [6,1,3]);
const SPEED_TILES: [[i32; 3]; 3] = [[6,0,2], [0,0,4], [1,0,5]];
pub(crate) const SPEEDOMETER: Story = Story {
    resource: "create:ponder/gauges.nbt",
    id: "speedometer",
    ticks: 431,
    steps: &[
        Step(0, Action::Show(BASE, ABOVE)),
        Step(0, Action::Spin(SPEED_LINE, 32.)),
        Step(0, Action::Spin(one(SPEED_TILES[0][0],0,SPEED_TILES[0][2]), -16.)),
        Step(0, Action::Spin(one(SPEED_TILES[1][0],0,SPEED_TILES[1][2]), -16.)),
        Step(0, Action::Spin(one(SPEED_TILES[2][0],0,SPEED_TILES[2][2]), -16.)),
        show(7,6,1,3), show(9,5,1,3), show(11,4,1,3), show(13,3,1,3),
        show(15,2,1,3), show(17,1,1,3), show(19,0,1,3),
        Step(29, Action::Set([2,1,3], "create:speedometer[axis_along_first=true,facing=up]")),
        Step(39, Action::Cue {len:80, key:"text_1", at:[2.5,2.,3.5], tint:None, keyframe:true}),
        Step(129, Action::Spin(SPEED_LINE, 128.)),
        Step(129, Action::Spin(one(SPEED_TILES[0][0],0,SPEED_TILES[0][2]), -64.)),
        Step(129, Action::Spin(one(SPEED_TILES[1][0],0,SPEED_TILES[1][2]), -64.)),
        Step(129, Action::Spin(one(SPEED_TILES[2][0],0,SPEED_TILES[2][2]), -64.)),
        Step(129, Action::RotationSpeedSmall([6,1,3], 0, 128.)),
        Step(134, Action::Success([2,1,3])),
        Step(164, Action::RightItem(80, [2.5,1.5,3.], "create:goggles")),
        Step(171, Action::Cue {len:80, key:"text_2", at:[2.5,1.5,3.], tint:Some(0xff00_84ff), keyframe:true}),
        Step(271, Action::Show(Area([2,1,1], [2,1,2]), SOUTH)),
        Step(281, Action::Power(Area([2,1,1], [2,1,2]), true)),
        Step(281, Action::Redstone([2,1,2])),
        Step(301, Action::Cue {len:120, key:"text_3", at:[2.5,1.15,2.5], tint:Some(0xffff_5d6c), keyframe:true}),
    ],
};
pub(crate) const STRESSOMETER: Story = Story {
    resource: "create:ponder/gauges.nbt",
    id: "stressometer",
    ticks: 456,
    steps: &[
        Step(0, Action::Show(BASE, ABOVE)),
        Step(0, Action::Spin(SPEED_LINE, 32.)),
        Step(0, Action::Spin(one(SPEED_TILES[0][0],0,SPEED_TILES[0][2]), -16.)),
        Step(0, Action::Spin(one(SPEED_TILES[1][0],0,SPEED_TILES[1][2]), -16.)),
        Step(0, Action::Spin(one(SPEED_TILES[2][0],0,SPEED_TILES[2][2]), -16.)),
        show(7,6,1,3), show(9,5,1,3), show(11,4,1,3), show(13,3,1,3),
        show(15,2,1,3), show(17,1,1,3), show(19,0,1,3),
        Step(29, Action::Set([2,1,3], "create:stressometer[axis_along_first=true,facing=up]")),
        Step(39, Action::Cue {len:80, key:"text_1", at:[2.5,2.,3.5], tint:None, keyframe:true}),
        Step(129, Action::Set([5,1,3],crate::ponder::stress::CRUSHER)),
        Step(129, Action::Spin(one(5,1,3),32.)), Step(129, Action::StressValue(0.5)),
        Step(129, Action::Redstone([2,1,3])),
        Step(149, Action::Set([4,1,3],crate::ponder::stress::CRUSHER)),
        Step(149, Action::Spin(one(4,1,3),32.)), Step(149, Action::StressValue(0.9)),
        Step(149, Action::Redstone([2,1,3])),
        Step(189, Action::RightItem(80, [2.5,1.5,3.], "create:goggles")),
        Step(196, Action::Cue {len:80, key:"text_2", at:[2.5,1.5,3.], tint:Some(0xff00_84ff), keyframe:true}),
        Step(296, Action::Show(Area([2,1,1], [2,1,2]), SOUTH)),
        Step(306, Action::Power(Area([2,1,1], [2,1,2]), true)),
        Step(306, Action::Redstone([2,1,2])),
        Step(326, Action::Cue {len:120, key:"text_3", at:[2.5,1.15,2.5], tint:Some(0xffff_5d6c), keyframe:true}),
    ],
};

// ChainDriveScenes.chainDriveAsRelay, exact 6×4×5 / 40-cell relay.
const CHAIN_RELAY_HASH: [u8;32] = [
    0x19,0x08,0x2c,0xd3,0xf7,0x11,0x96,0x05,0xf5,0x92,0x1e,0x7e,0xa8,0x04,0x13,0x1e,
    0xee,0x71,0x4a,0xf9,0xe8,0xe9,0x31,0xfd,0xf8,0xec,0xc7,0xe5,0x8a,0x9a,0x0a,0x83,
];
const CHAIN_RELAY: Story = Story {
    resource:"create:ponder/chain_drive/relay.nbt",
    id:"chain_drive",
    ticks:372,
    steps:&[
        Step(0,Action::Show(BASE,ABOVE)),
        Step(0,Action::Spin(Area([0,1,0],[5,3,4]),32.)),
        Step(0,Action::Spin(one(5,0,1),-16.)),
        Step(0,Action::Show(one(0,1,3),ABOVE)),
        Step(0,Action::Spin(one(0,1,3),0.)),
        Step(5,Action::Show(Area([5,1,2],[4,1,2]),BELOW)),
        show(20,3,1,2),show(25,3,1,1),show(25,3,1,3),
        show(30,3,1,0),show(30,3,1,4),
        show(40,2,1,3),show(45,1,1,3),
        Step(50,Action::Spin(one(0,1,3),64.)),
        Step(50,Action::Success([0,1,3])),
        Step(70,Action::Cue {len:60,key:"text_1",at:[3.,1.5,4.5],tint:None,keyframe:true}),
        Step(130,Action::Show(Area([2,1,0],[2,1,1]),[1,0,0])),
        Step(140,Action::RotationDirection([2,1,0],0,32.)),
        Step(140,Action::RotationDirection([2,1,1],0,32.)),
        speech(160,60,"text_2",[2.,1.5,1.5]),
        Step(210,Action::Hide(Area([2,1,0],[2,1,1]),[-1,0,0])),
        Step(235,Action::Marker),
        Step(235,Action::RightClick {len:30,item:"create:wrench",at:[3.5,2.,0.5],down:true}),
        Step(242,Action::Set([3,1,0],"create:encased_chain_drive[axis=y,axis_along_first=false,part=start]")),
        Step(282,Action::Show(Area([3,2,0],[3,3,0]),BELOW)),
        Step(292,Action::RotationDirection([3,3,0],1,32.)),
        speech(302,60,"text_3",[3.5,2.5,0.5]),
    ],
};
pub(crate) fn chain_slide(pos: [i32; 3]) -> bool {
    matches!(pos,[2,1,0] | [2,1,1] | [3,2,0] | [3,3,0])
}

// KineticsScenes::cogsSpeedUp. Both mechanisms occupy exactly two
// non-air cells in the selected 1×2×2 region of the original template.
const COG_SPEEDUP_HASH: [u8;32] = [
    0xf8, 0xd9, 0xa9, 0xcc, 0xfe, 0x00, 0x4b, 0x22, 0xcc, 0xcb, 0x6f, 0xc7, 0x54, 0xb7, 0x90, 0x33,
    0x46, 0xa8, 0x48, 0x2b, 0xa2, 0x5c, 0xaf, 0xde, 0xf1, 0x14, 0x8b, 0x29, 0x13, 0x23, 0xe3, 0x48,
];
const LOWER_COG: [i32;3] = [3,1,2];
const UPPER_COG: [i32;3] = [3,2,3];
pub(crate) const COG_PIVOT: [f32;3] = [3.5,2.,3.];
const COG_SPEEDUP: Story = Story {
    resource:"create:ponder/cog/speedup.nbt",
    id:"cog_speedup",
    ticks:420,
    steps:&[
        Step(0,Action::Show(BASE,ABOVE)),
        Step(0,Action::Spin(Area([0,1,2],[5,1,2]),32.)),
        Step(0,Action::Spin(one(5,0,3),-16.)),
        Step(5,Action::Show(Area([5,1,2],[4,1,2]),BELOW)),
        Step(15,Action::Set(LOWER_COG,"create:large_cogwheel[axis=x]")),
        Step(15,Action::Set(UPPER_COG,"create:cogwheel[axis=x]")),
        Step(15,Action::Spin(Area([0,2,3],[3,2,3]),-64.)),
        Step(15,Action::Show(Area(LOWER_COG,UPPER_COG),[1,0,0])),
        speech(15,60,"text_1",[3.,2.5,3.5]),
        Step(95,Action::Show(Area([0,1,2],[2,2,3]),BELOW)),
        Step(95,Action::Cue {len:80,key:"text_2",at:[1.5,2.5,3.],tint:Some(0xff8c_ba51),keyframe:true}),
        Step(125,Action::RotationSpeedSmall(UPPER_COG,0,-64.)),
        Step(185,Action::Cue {len:30,key:"shared.rpm32",at:[0.,2.5,3.5],tint:Some(0xffff_55ff),keyframe:false}),
        Step(190,Action::Cue {len:30,key:"shared.rpm16",at:[0.,1.5,2.5],tint:Some(0xff00_84ff),keyframe:false}),
        Step(235,Action::Spin(Area(LOWER_COG,[0,2,3]),0.)),
        Step(250,Action::Set(LOWER_COG,"create:cogwheel[axis=x]")),
        Step(250,Action::Set(UPPER_COG,"create:large_cogwheel[axis=x]")),
        Step(255,Action::Spin(Area([0,1,2],[3,1,2]),32.)),
        Step(255,Action::Spin(Area([0,2,3],[3,2,3]),-16.)),
        Step(255,Action::Cue {len:80,key:"text_3",at:[1.5,2.5,3.],tint:Some(0xffff_5d6c),keyframe:true}),
        Step(265,Action::RotationSpeed(UPPER_COG,0,-16.)),
        Step(345,Action::Cue {len:60,key:"shared.rpm8",at:[0.,2.5,3.5],tint:Some(0xff22_ff22),keyframe:false}),
        Step(350,Action::Cue {len:60,key:"shared.rpm16",at:[0.,1.5,2.5],tint:Some(0xff00_84ff),keyframe:false}),
    ],
};

/// Catnip AnimateElementInstruction: 235 up by 1 in five ticks,
/// 240 +180° in ten, 250 exchange the exact original blockstates,
/// +180° instantly (0° geometrically), and descend in five ticks.
/// Pivot is the original Simple.fromTo AABB center, not either gear.
pub(crate) fn cog_swap(s: &Story, pos: [i32;3], t: u16) -> Option<([f32;3], f32)> {
    if s.id != COG_SPEEDUP.id || !matches!(pos,LOWER_COG | UPPER_COG) || !(235..255).contains(&t) {
        return None;
    }
    let clamped = |start: u16, len| f32::from(t.saturating_sub(start)).min(len) / len;
    let y = clamped(235,5.) - clamped(250,5.);
    let x_turn = if t < 250 { 180. * clamped(240,10.) } else { 0. };
    Some(([0.,y,0.],x_turn))
}

pub const STORIES: &[Story] = &[
    Story {
        resource: "create:ponder/shaft/relay.nbt",
        id: "shaft",
        ticks: 65,
        steps: &[
            Step(0, Action::Show(BASE, ABOVE)),
            Step(0, Action::Show(GAUGE, ABOVE)),
            Step(0, Action::Spin(GAUGE, 0.)),
            Step(0, Action::Spin(one(5, 0, 1), -32.)), // Speed in the original shaft/relay NBT.
            Step(5, Action::Show(one(5, 1, 2), BELOW)),
            Step(20, Action::Show(one(4, 1, 2), BELOW)),
            Step(25, Action::Show(one(3, 1, 2), BELOW)),
            Step(25, Action::CameraY(70.)),
            Step(30, Action::Show(one(2, 1, 2), BELOW)),
            Step(35, Action::Show(one(1, 1, 2), BELOW)),
            Step(35, Action::Spin(GAUGE, 64.)),
            Step(35, Action::Success([0, 1, 2])),
            Step(
                45,
                Action::Speak {
                    len: 1000,
                    key: "text_1",
                    at: [3., 1.5, 2.5],
                },
            ),
        ],
    },
    Story {
        resource: "create:ponder/shaft/encasing.nbt",
        id: "shaft_casing",
        ticks: 124,
        steps: &[
            Step(0, Action::Show(BASE, ABOVE)),
            Step(0, Action::Show(SHAFTS, BELOW)),
            Step(
                20,
                Action::RightClick {
                    len: 60,
                    item: "create:andesite_casing",
                    at: [3.5, 2., 2.5],
                    down: true,
                },
            ),
            Step(
                27,
                Action::Set([3, 1, 2], "create:andesite_encased_shaft[axis=x]"),
            ),
            Step(27, Action::Spin(SHAFTS, 32.)),
            Step(
                37,
                Action::RightClick {
                    len: 60,
                    item: "create:brass_casing",
                    at: [1.5, 1., 2.5],
                    down: false,
                },
            ),
            Step(
                44,
                Action::Set([1, 1, 2], "create:brass_encased_shaft[axis=x]"),
            ),
            Step(44, Action::Spin(SHAFTS, 32.)),
            Step(
                54,
                Action::Speak {
                    len: 100,
                    key: "text_1",
                    at: [1.5, 2., 2.5],
                },
            ),
        ],
    },
    Story {
        resource: "create:ponder/clutch.nbt",
        id: "clutch",
        ticks: 211,
        steps: &[
            Step(0, Action::Show(BASE, ABOVE)),
            Step(0, Action::Show(LEVER, ABOVE)),
            Step(0, Action::Show(GAUGE, ABOVE)),
            Step(0, Action::Spin(DRIVE, 32.)),
            Step(0, Action::Spin(one(5, 0, 1), -16.)),
            Step(0, Action::Spin(GAUGE, 0.)),
            show(5, 5, 1, 2),
            show(20, 4, 1, 2),
            show(25, 3, 1, 2),
            show(30, 2, 1, 2),
            show(35, 1, 1, 2),
            Step(35, Action::Spin(GAUGE, 32.)),
            Step(35, Action::Success([0, 1, 2])),
            speech(45, 50, "text_1", [3.5, 2., 2.5]),
            Step(105, Action::Power(WIRE, true)),
            Step(105, Action::Redstone([3, 1, 0])),
            Step(105, Action::Spin(INPUT, 0.)),
            speech(125, 50, "text_2", [3.5, 2., 2.5]),
            Step(195, Action::Power(WIRE, false)),
            Step(195, Action::Redstone([3, 1, 0])),
            Step(195, Action::Spin(INPUT, 32.)),
            Step(195, Action::Success([0, 1, 2])),
        ],
    },
    Story {
        resource: "create:ponder/gearshift.nbt",
        id: "gearshift",
        ticks: 331,
        steps: &[
            Step(0, Action::Show(BASE, ABOVE)),
            Step(0, Action::Show(LEVER, ABOVE)),
            Step(0, Action::Spin(DRIVE, 32.)),
            Step(0, Action::Spin(one(5, 0, 1), -16.)),
            show(5, 5, 1, 2),
            show(20, 4, 1, 2),
            show(25, 3, 1, 2),
            show(30, 2, 1, 2),
            show(35, 1, 1, 2),
            speech(45, 50, "text_1", [3.5, 2., 2.5]),
            Step(105, Action::Power(WIRE, true)),
            Step(105, Action::Redstone([3, 1, 0])),
            Step(105, Action::Spin(INPUT, -32.)),
            speech(135, 50, "text_2", [3.5, 2., 2.5]),
            Step(195, Action::Power(WIRE, false)),
            Step(195, Action::Redstone([3, 1, 0])),
            Step(195, Action::Spin(INPUT, 32.)),
            Step(255, Action::Power(WIRE, true)),
            Step(255, Action::Redstone([3, 1, 0])),
            Step(255, Action::Spin(INPUT, -32.)),
            Step(315, Action::Power(WIRE, false)),
            Step(315, Action::Redstone([3, 1, 0])),
            Step(315, Action::Spin(INPUT, 32.)),
        ],
    },
    Story {
        resource: "create:ponder/creative_motor.nbt",
        id: "creative_motor",
        ticks: 201,
        steps: &[
            Step(0, Action::Show(BASE, ABOVE)),
            Step(0, Action::Spin(MOTOR, -16.)),
            show(5, 1, 1, 2),
            show(10, 2, 1, 2),
            show(15, 3, 1, 2),
            speech(25, 50, "text_1", [3.5, 2., 2.5]),
            Step(
                95,
                Action::Click {
                    len: 60,
                    at: [3.5625, 1.5, 2.1875],
                    sneak: false,
                },
            ),
            speech(115, 60, "text_2", [3.5625, 1.5, 2.1875]),
            Step(175, Action::Spin(MOTOR, -64.)),
        ],
    },
    Story {
        resource: "create:ponder/hand_crank.nbt",
        id: "hand_crank",
        ticks: 279,
        steps: &[
            Step(0, Action::Show(BASE, ABOVE)),
            // Original subtracts the crank cell, then reveals it separately at tick 15.
            Step(5, Action::Show(Area([0, 1, 0], [5, 1, 5]), BELOW)),
            Step(5, Action::Show(CRANK_COLUMN, BELOW)),
            Step(15, Action::Show(CRANK, BELOW)),
            speech(35, 70, "text_1", [2., 2.5, 2.5]),
            Step(
                115,
                Action::Click {
                    len: 40,
                    at: [2.5, 2.5, 2.5],
                    sneak: false,
                },
            ),
            Step(122, Action::Spin(CRANK_ASSEMBLY, 32.)),
            Step(122, Action::Spin(CRANK_COLUMN, -64.)),
            Step(122, Action::Success([1, 3, 3])),
            speech(132, 50, "text_2", [2., 2.5, 2.5]),
            Step(167, Action::Spin(CRANK_ASSEMBLY, 0.)),
            Step(
                182,
                Action::Click {
                    len: 40,
                    at: [2.5, 2.5, 2.5],
                    sneak: true,
                },
            ),
            Step(189, Action::Spin(CRANK_ASSEMBLY, -32.)),
            Step(189, Action::Spin(CRANK_COLUMN, 64.)),
            Step(189, Action::Success([1, 3, 3])),
            speech(199, 90, "text_3", [2., 2.5, 2.5]),
            Step(234, Action::Spin(CRANK_ASSEMBLY, 0.)),
        ],
    },
    Story {
        resource: "create:ponder/cog/small.nbt",
        id: "cogwheel",
        ticks: 205,
        steps: &[
            Step(0, Action::Show(BASE, ABOVE)),
            Step(0, Action::Show(one(4, 1, 1), ABOVE)),
            Step(0, Action::Spin(Area([1, 1, 3], [1, 1, 5]), 32.)),
            Step(0, Action::Spin(Area([1, 1, 1], [4, 1, 2]), 32.)),
            Step(0, Action::Spin(one(4, 1, 1), 0.)),
            Step(0, Action::Spin(one(0, 1, 2), -32.)),
            Step(0, Action::Spin(one(2, 1, 2), -32.)),
            Step(0, Action::Spin(one(4, 1, 2), -32.)),
            Step(0, Action::Spin(one(2, 1, 1), -32.)),
            Step(0, Action::Spin(one(2, 0, 5), -16.)),
            Step(5, Action::Show(Area([1, 1, 3], [1, 1, 5]), BELOW)),
            show(20, 1, 1, 2),
            show(25, 0, 1, 2),
            show(25, 2, 1, 2),
            show(30, 3, 1, 2),
            show(35, 4, 1, 2),
            Step(35, Action::Spin(one(4, 1, 1), 64.)),
            Step(35, Action::Success([4, 1, 1])),
            speech(45, 60, "text_1", [1., 1.5, 2.5]),
            Step(105, Action::Show(Area([1, 1, 1], [2, 1, 1]), SOUTH)),
            speech(135, 100, "text_2", [1.5, 1.5, 2.]),
        ],
    },
    DEPLOYER_REDSTONE,
    POWERED_LATCH,
    POWERED_TOGGLE_LATCH,
    LARGE_COG,
    GEARBOX,
    SPEEDOMETER,
    ANALOG_LEVER,
    CHAIN_RELAY,
    COG_SPEEDUP,
    crate::ponder::water::WATER,
    // Private combined review snapshot; canonical subjects only. Not installed.
    PULSE_EXTENDER,
    PULSE_REPEATER,
    crate::ponder::cogcase::STORY,
    crate::ponder::bigwater::STORY,
    STRESSOMETER,
    crate::ponder::fan::STORY,
    crate::ponder::sails::SAIL,
    crate::ponder::sails::SAIL_FRAME,
];

/// Original template plus the original state's resolved Horizon registry id.
/// Unused states, NBT fields and entities from the resource are never drawn.
pub struct Loaded(pub BTreeMap<[i32; 3], BlockState>, pub(crate) Option<std::sync::Arc<crate::ponder::belt::Art>>, pub(crate) Option<std::sync::Arc<mod_api::ModelPart>>);
impl Loaded {
    pub fn load(h: &dyn ClientHost, story: &Story) -> Option<Self> {
        let id = Identifier::parse(story.resource).ok()?;
        let data = h.resource(PackType::ClientResources, &id)?;
        if let Some(hash) = story.source_hash() {
            if !template_matches(&data, hash) {
                return None;
            }
            for &Step(_, action) in story.steps {
                if let Action::Set(_, state) = action {
                    h.block_state_id(state)?;
                }
            }
        }
        if story.id==crate::ponder::bigwater::STORY.id {crate::ponder::bigwater::preflight(h)?;}
        if story.id == "cogwheel_casing" { crate::ponder::cogcase::preflight(h)?; }
        if story.id == crate::ponder::water::WATER.id {
            crate::ponder::water::preflight(h)?;
        }
        // Old official templates omit INVERTED. Horizon resolves omitted properties
        // against its genuine registered default. Reject an incompatible local definition.
        if matches!(story.id, "pulse_extender"|"pulse_repeater") {
            let block=format!("create:{}",story.id);
            let st=h.block_state_id(&block)?;
            let full=h.block_state_string(st)?;
            if crate::kinetics::prop(&full,"inverted")!=Some("false"){return None;}
        }
        if story.id == ANALOG_LEVER.id {
            crate::create::model_ref(crate::redstone::LEVER_HANDLE)?;
            let t = crate::schematic_io::decode(&data)?;
            for &Step(_, action) in story.steps {
                if let Action::WirePower(pos, value) = action {
                    let cell = t.blocks.iter().find(|c| c.0 == pos)?;
                    let state = wire_power(&t.palette[cell.1], value)?;
                    h.block_state_id(&state)?;
                }
            }
        }
        if story.id == CHAIN_RELAY.id {
            crate::create::model_ref("create:block/shaft")?;
            h.item_key(&Identifier::parse("create:wrench").ok()?)?;
        }
        if matches!(story.id,"speedometer"|"stressometer") {
            for part in ["create:block/gauge/dial", crate::kinetics::gauge_head(story.id=="stressometer"), "create:block/shaft"] { crate::create::model_ref(part)?; }
            h.item_key(&Identifier::parse("create:goggles").ok()?)?;
        }
        if story.id == DEPLOYER_REDSTONE.id || matches!(story.id,"speedometer"|"stressometer"|"fan_direction") {
            if story.id == DEPLOYER_REDSTONE.id && [
                crate::deployer::POLE,
                crate::deployer::HAND_POINTING,
                "create:block/shaft_half",
            ]
            .into_iter()
            .any(|path| crate::create::model_ref(path).is_none())
            {
                return None;
            }
            // The generated toggle cells are known original lever/wire. Both
            // visual states must resolve up front; no fixed substitute.
            let template = crate::schematic_io::decode(&data)?;
            for (pos, palette) in template.blocks {
                if story
                    .steps
                    .iter()
                    .any(|Step(_, a)| matches!(a, Action::Power(area, _) if area.has(pos)))
                {
                    let before = &template.palette[palette];
                    for powered in [false, true] {
                        let changed = power_state(before, powered)?;
                        h.block_state_id(&changed)?;
                    }
                }
            }
        }
        if matches!(story.id,"sail"|"sail_frame"){crate::ponder::sail_assets(h,story)?;}
        let mut loaded = Self::resolve(&data, |s| scene_state(h, story, s))?;
        if story.id == crate::ponder::fan::STORY.id {
            crate::create::model_ref(crate::kinetics::FAN_PROPELLER)?;
            crate::create::model_ref("create:block/shaft_half")?;
            loaded.2=Some(std::sync::Arc::new(crate::ponder::fan_bake(h)?));
            if loaded.0.contains_key(&crate::ponder::fan::BIRD) {return None}
        }
        if story.id == GEARBOX.id {
            for name in ["create:block/gearbox/block", "create:block/shaft_half", crate::kinetics::BELT_PULLEY] {
                crate::create::model_ref(name)?;
            }
            loaded.1 = Some(std::sync::Arc::new(crate::ponder::belt::Art::create(h)?));
        }
        Some(loaded)
    }
    pub fn resolve(
        data: &[u8],
        mut resolve: impl FnMut(&str) -> Option<BlockState>,
    ) -> Option<Self> {
        let t = crate::schematic_io::decode(data)?;
        Self::resolve_template(t, &mut resolve)
    }
    pub(crate) fn resolve_template(
        t: crate::schematic_io::Template,
        mut resolve: impl FnMut(&str) -> Option<BlockState>,
    ) -> Option<Self> {
        if !bounded_template(&t) {
            return None;
        }
        let palette: Vec<_> = t
            .palette
            .iter()
            .map(|s| {
                let air = matches!(
                    crate::kinetics::block_of(s),
                    "minecraft:air"
                        | "minecraft:cave_air"
                        | "minecraft:void_air"
                        | "minecraft:structure_void"
                );
                if air {
                    Some(None)
                } else {
                    resolve(s).map(Some)
                }
            })
            .collect::<Option<_>>()?;
        Some(Self(
            t.blocks
                .into_iter()
                .filter_map(|(p, i)| palette[i].map(|s| (p, s)))
                .collect(),
            None,None,
        ))
    }
}

pub(crate) fn bounded_template(t: &crate::schematic_io::Template) -> bool {
    t.size.iter().all(|&n| n <= 16) && t.blocks.len() <= 384
}

/// State adapter shared by normal and QA loaders. Interprets only the same
/// three known dry rotors and the bounded original Ponder-only carrier.
pub(crate) fn scene_state(h: &dyn ClientHost, story: &Story, s: &str) -> Option<BlockState> {
    if let Some(st) = h.block_state_id(s) {
        return Some(st);
    }
    let block = crate::kinetics::block_of(s);
    if story.id == crate::ponder::water::WATER.id && crate::ponder::water::scaffold(s) {
        return h.block_state_id(crate::ponder::rotors::CARRIER);
    }
    if matches!(block, "create:shaft" | "create:cogwheel" | "create:large_cogwheel")
        && crate::kinetics::prop(s, "waterlogged") == Some("false")
    {
        let axis = crate::kinetics::prop(s, "axis")?;
        return h.block_state_id(&format!("{block}[axis={axis}]"));
    }
    if story.id == GEARBOX.id
        && block == "create:belt"
        && crate::kinetics::prop(s, "waterlogged").is_none()
    {
        return h.block_state_id(&crate::kinetics::parse_belt(s)?.state_string());
    }
    None
}

pub(crate) fn power_state(before: &str, active: bool) -> Option<String> {
    let (property, next) = if crate::kinetics::block_of(before) == "minecraft:redstone_wire" {
        ("power", if active { "15" } else { "0" })
    } else {
        ("powered", if active { "true" } else { "false" })
    };
    crate::kinetics::prop(before, property)?;
    Some(crate::plotsrv::with_prop(before, property, next))
}

impl Story {
    pub(crate) fn source_hash(&self) -> Option<[u8; 32]> {
        match self.id {
            "deployer_redstone" => Some(DEPLOYER_TEMPLATE_HASH),
            "powered_latch" => Some(POWERED_LATCH_HASH),
            "powered_toggle_latch" => Some(POWERED_TOGGLE_LATCH_HASH),
            "large_cogwheel" => Some(LARGE_COG_HASH),
            "gearbox" => Some(GEARBOX_HASH),
            "speedometer" | "stressometer" => Some(SPEEDOMETER_HASH),
            "analog_lever" => Some(ANALOG_INTERNAL_HASH),
            "chain_drive" => Some(CHAIN_RELAY_HASH),
            "cog_speedup" => Some(COG_SPEEDUP_HASH),
            "large_water_wheel" => Some(crate::ponder::bigwater::HASH),
            "cogwheel_casing" => Some(crate::ponder::cogcase::HASH),
            "pulse_extender" => Some(PULSE_EXTENDER_HASH),
            "pulse_repeater" => Some(PULSE_REPEATER_HASH),
            "water_wheel" => Some(crate::ponder::water::HASH),
            "fan_direction"=>Some(crate::ponder::fan::HASH),
            "sail"|"sail_frame"=>Some(crate::ponder::sails::HASH),
            _ => None,
        }
    }

    pub(crate) fn circuit(&self) -> bool {
        matches!(self.id, "powered_latch" | "powered_toggle_latch" | "pulse_extender" | "pulse_repeater")
    }
}

pub(crate) fn template_matches(data: &[u8], original: [u8; 32]) -> bool {
    use sha2::{Digest, Sha256};
    data.len() <= 262_144 && Sha256::digest(data)[..] == original
}

/// Create AnimateBlockEntityInstruction adds distance / duration to the
/// scene-only BE and snaps to its target on the last tick. Source builder
/// idle timestamps are zero-based; the first update is visible at at+1.
pub(crate) fn deployer_offset(story: &Story, pos: [i32; 3], t: u16) -> Option<f32> {
    let mut offset = None;
    for &Step(start, a) in story.steps {
        if let Action::DeployerMove(at, delta, len) = a
            && at == pos
        {
            let elapsed = t.saturating_sub(start).min(len);
            let from = offset.unwrap_or(0.0f32);
            let per_tick = f64::from(delta) * (1.0 / f64::from(len));
            offset = Some(if elapsed == len {
                from + delta
            } else {
                // Java getter/setter round back to float after each scene tick.
                (0..elapsed).fold(from, |v, _| (f64::from(v) + per_tick) as f32)
            });
        }
    }
    offset
}

impl Action {
    pub(crate) fn speaking(self) -> Option<(u16, &'static str, [f32; 3], Option<u32>)> {
        match self {
            Self::Speak { len, key, at } => Some((len, key, at, None)),
            Self::Cue {
                len, key, at, tint, ..
            } => Some((len, key, at, tint)),
            _ => None,
        }
    }
}

/// Circuits lower each Java property mutation to a complete registered
/// state. Multiple mutations of one cell at one tick resolve in order.
/// The exact original wire strengths are projected into display-only states.
pub(crate) fn wire_power(before: &str, value: u8) -> Option<String> {
    if crate::kinetics::block_of(before) != "minecraft:redstone_wire" || value > 15 {
        return None;
    }
    crate::kinetics::prop(before, "power")?;
    Some(crate::plotsrv::with_prop(before, "power", &value.to_string()))
}

pub(crate) fn analog_lever_at(s: &Story, pos: [i32; 3]) -> bool {
    s.id == ANALOG_LEVER.id && pos == [2,2,2]
}

/// The virtual AnalogLeverBlockEntity uses Catnip EXP at .2. Recompute
/// on seek/Replay without inserting anything into the real level's map.
pub(crate) fn analog_value(s: &Story, pos: [i32; 3], t: u16) -> Option<f32> {
    if !analog_lever_at(s, pos) { return None; }
    let mut value = 0_f32;
    let mut target = 0_f32;
    let mut steps = s.steps.iter().peekable();
    for tick in 0..=t {
        while steps.peek().is_some_and(|step| step.0 <= tick) {
            if let Action::Analog(v) = steps.next()?.1 {
                target = f32::from(v);
            }
        }
        value = (f64::from(value) + f64::from(target - value) * f64::from(0.2_f32)) as f32;
    }
    Some(value)
}

pub(crate) fn circuit_state(story: &Story, pos: [i32; 3], tick: u16) -> Option<&'static str> {
    story.steps.iter().rev().find_map(|&Step(t, action)| {
        (t <= tick)
            .then_some(match action {
                Action::Set(at, state) if at == pos => Some(state),
                _ => None,
            })
            .flatten()
    })
}

/// Предметы со сценами и номера сцен (`ponder::library`).
pub fn subjects() -> &'static [(&'static str, Vec<usize>)] {
    &crate::ponder::library::get().subjects
}
pub fn choices(item: &str) -> Option<&'static [usize]> {
    subjects().iter().find(|entry| entry.0 == item).map(|entry| entry.1.as_slice())
}
/// Сцена из кода; у сцен из файлов — None.
pub(crate) fn at_scene(id: usize) -> Option<&'static Story> {
    STORIES.get(id)
}
pub fn revealed(story: &Story, pos: [i32; 3], t: u16) -> bool {
    reveal_track(story, pos, f32::from(t)).is_some()
}

pub fn reveal_track(story: &Story, pos: [i32; 3], t: f32) -> Option<([f32; 3], f32)> {
    let mut active = None;
    for &Step(at, action) in story.steps {
        if f32::from(at) > t {
            break;
        }
        match action {
            // An already visible cell belongs to the merged base section
            // and still uses its first reveal. A later hide splits it off.
            Action::Show(area, normal) if area.has(pos)
                && !matches!(active, Some((_, _, false))) =>
            {
                active = Some((at, normal, false));
            }
            Action::Hide(area, normal) if area.has(pos) && active.is_some() => {
                active = Some((at, normal, true));
            }
            _ => {}
        }
    }
    let (start, normal, hiding) = active?;
    let elapsed = ((t - f32::from(start)) / 15.).clamp(0., 1.);
    if hiding && elapsed == 1. {
        return None;
    }
    let f = if hiding { elapsed } else { 1. - elapsed };
    let sign = if hiding { 1. } else { -1. };
    // Ponder 1.0.82 FadeInto/OutOfSceneInstruction + WorldSectionElement:
    // hidden slides TO its direction; reveal starts FROM the opposite side.
    Some((normal.map(|n| f32::from(n) * 0.5 * sign * f * f), 1. - f * f))
}
pub fn phase(story: &Story, pos: [i32; 3], t: u16) -> (f32, f32) {
    let mut last = 0;
    let mut phase = 0.;
    let mut rpm = if story.id == "shaft" && RAIL.has(pos) {
        64.
    } else {
        0.
    };
    for &Step(at, action) in story.steps.iter() {
        if at > t {
            break;
        }
        if let Action::Spin(area, speed) = action
            && area.has(pos)
        {
            phase += f32::from(at - last) * rpm * 0.3;
            (last, rpm) = (at, speed);
        }
    }
    (phase + f32::from(t - last) * rpm * 0.3, rpm)
}

/// The source drive for both transmission lessons is east (+X); their
/// authored scene speed changes are on the west (output) branch. Read the
/// actual scene-local neighbor's accumulated phase, never a live world block.
/// Using the same track as the attached axle keeps their square ends aligned
/// through clutch stops and reversals.
pub(crate) fn split_port_phase(
    story: &Story, pos: [i32; 3], axis: usize, sign: i32, tick: u16,
) -> Option<f32> {
    if !matches!(story.id, "clutch" | "gearshift")
        || pos != [3, 1, 2]
        || axis != 0
        || !matches!(sign, -1 | 1)
    {
        return None;
    }
    Some(phase(story, [pos[0] + sign, pos[1], pos[2]], tick).0)
}

/// SpeedGaugeBlockEntity.getDialTarget (vanilla Create config defaults) and
/// GaugeBlockEntity.tick's 0.125 chaser. The Ponder trace retains the source target and easing.
pub fn dial(story: &Story, pos: [i32; 3], end: u16) -> f32 {
    let mut value = 0.0;
    let first = match story.id { "speedometer" => 29, "cog_speedup" => 95, _ => 0 };
    for t in first..=end {
        let speed = phase(story, pos, t).1.abs();
        let target = if speed < 30.0 {
            speed / 30.0 * 0.45
        } else if speed < 100.0 {
            0.45 + (speed - 30.0) / 70.0 * 0.30
        } else {
            0.75 + (speed - 100.0) / 156.0 * 0.375
        };
        value += (target - value) * 0.125;
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    // Capture with --nocapture for tools/audit_ponder_routes.py. These are the
    // actual registered choice slices resolved by production, not source regex.
    #[test]
    fn registered_original_ponder_audit_rows() {
        let mut subjects=std::collections::BTreeSet::new();
        for &(subject,_) in super::subjects() {
            assert!(subjects.insert(subject));
            let routes=choices(subject).unwrap();
            assert!(!routes.is_empty());
            let mut chapters=std::collections::BTreeSet::new();
            for (n,i) in routes.iter().enumerate() {
                let Some(s)=at_scene(*i) else { assert!(crate::ponder::library::file(*i).is_some()); continue };
                assert!(chapters.insert(s.resource));
                println!("PONDER_BINDING\t{subject}\t{n}\t{}\t{}\t{}",s.id,s.resource,s.ticks);
            }
        }
    }
    #[test]
    fn exact_subject_aliases_and_order() {
        assert_eq!(choices(SHAFT), Some(&[0, 1][..]));
        let casing = choices("create:brass_casing").unwrap();
        assert_eq!((casing[0], casing.len()), (1, 2));
        assert_eq!(crate::ponder::library::file(casing[1]), Some("physblock:belt_casing"));
        assert!(choices("workshop:shaft").is_none());
        assert!(choices("create:mechanical_press").is_some());
        assert_eq!(choices("create:gearbox"), Some(&[11][..]));
        assert_eq!(choices("create:large_cogwheel"), Some(&[15, 10, 19][..]));
    }
    #[test]
    fn shaft_relays_in_original_order_and_keeps_rotation_phase() {
        let s = &STORIES[0];
        assert!(!revealed(s, [5, 1, 2], 4));
        assert!(revealed(s, [5, 1, 2], 5));
        assert!(!revealed(s, [1, 1, 2], 34));
        assert_eq!(phase(s, [0, 1, 2], 34), (0., 0.));
        assert_eq!(phase(s, [0, 1, 2], 36), (19.2, 64.));
        assert_eq!(dial(s, [0, 1, 2], 34), 0.);
        assert!((dial(s, [0, 1, 2], 35) - 0.07446).abs() < 0.0001);
        let (v, a) = reveal_track(s, [5, 1, 2], 5.).unwrap();
        assert_eq!((v, a), ([0., 0.5, 0.], 0.));
        assert_eq!(reveal_track(s, [5, 1, 2], 20.), Some(([0.; 3], 1.)));
    }
    #[test]
    #[ignore = "requires the user's pinned Create 6.0.10 assets, never copied into the mod"]
    fn pinned_create_layouts_match_the_scene_events() {
        let dir = std::env::var_os("PB_PONDER_FIXTURES").expect("fixture directory");
        let checks: &[(&str, [i32; 3], &str)] = &[
            ("shaft/relay", [0, 1, 2], "create:speedometer"),
            ("shaft/encasing", [3, 1, 2], "create:shaft"),
            ("clutch", [3, 1, 2], "create:clutch"),
            ("gearshift", [3, 1, 2], "create:gearshift"),
            ("creative_motor", [3, 1, 2], "create:creative_motor"),
            ("hand_crank", [2, 2, 2], "create:hand_crank"),
            ("cog/small", [1, 1, 2], "create:cogwheel"),
            ("deployer/redstone", [3, 1, 3], "create:deployer"),
            ("powered_latch", [2, 1, 2], "create:powered_latch"),
            (
                "powered_toggle_latch",
                [2, 1, 2],
                "create:powered_toggle_latch",
            ),
            ("cog/large", [3, 1, 3], "create:large_cogwheel"),
            ("gearbox", [3, 2, 3], "create:gearbox"),
            ("gauges", [2, 1, 3], "create:shaft"),
            ("analog_lever", [2, 2, 2], "create:analog_lever"),
            ("chain_drive/relay", [3, 1, 0], "create:encased_chain_drive"),
            ("cog/speedup", [3, 1, 2], "create:shaft"),
            ("water_wheel", [3, 2, 2], "create:water_wheel"),
            ("pulse_extender", [2, 1, 2], "create:pulse_extender"),
            ("pulse_repeater", [2, 1, 2], "create:pulse_repeater"),
            ("cog/encasing", [2, 2, 2], "create:shaft"),
            ("large_water_wheel",[3,1,2],"create:large_water_wheel"),
            ("gauges",[2,1,3],"create:shaft"),
            ("fan/direction",crate::ponder::fan::FAN,"create:encased_fan"),
            ("sail",crate::ponder::sails::BEARING,"create:windmill_bearing"),
            ("sail",crate::ponder::sails::BEARING,"create:windmill_bearing"),
        ];
        assert_eq!(checks.len(), STORIES.len());
        for (s, &(leaf, at, block)) in STORIES.iter().zip(checks) {
            assert_eq!(s.resource, format!("create:ponder/{leaf}.nbt"));
            let bytes =
                std::fs::read(std::path::Path::new(&dir).join(format!("{leaf}.nbt"))).unwrap();
            if let Some(hash) = s.source_hash() {
                assert!(
                    template_matches(&bytes, hash),
                    "original exact geometry hash"
                );
                let mut edited = bytes.clone();
                edited[20] ^= 1;
                assert!(!template_matches(&edited, hash));
            }
            let t =
                crate::schematic_io::decode(&bytes).expect("bounded original named/gzipped NBT");
            assert!(t.size.iter().all(|&n| n <= 16));
            assert!(t.blocks.len() <= 384);
            let cell = t
                .blocks
                .iter()
                .find(|b| b.0 == at)
                .expect("original actor cell");
            assert_eq!(crate::kinetics::block_of(&t.palette[cell.1]), block);
            assert!(revealed(s, at, s.ticks));
            for &Step(tick, action) in s.steps {
                if let Action::Set(pos, _) = action {
                    assert!(
                        t.blocks.iter().any(|b| b.0 == pos),
                        "unavailable mutation {pos:?} @ {tick}"
                    );
                }
            }
        }
    }
    #[test]
    fn large_cog_changes_from_z_to_x_without_duplicate_upper_section() {
        let s = &LARGE_COG;
        let central = [3, 2, 3];
        assert_eq!(reveal_track(s, central, 35.), Some(([0.; 3], 1.)));
        let (position, alpha) = reveal_track(s, central, 102.5).unwrap();
        assert_eq!((position, alpha), ([0., 0., 0.125], 0.75));
        assert_eq!(reveal_track(s, central, 110.), None);
        assert_eq!(reveal_track(s, [3, 2, 4], 170.), None);
        assert_eq!(reveal_track(s, central, 115.), Some(([0., 0.5, 0.], 0.)));
        assert_eq!(reveal_track(s, central, 130.), Some(([0.; 3], 1.)));
        assert_eq!(phase(s, [3, 1, 3], 130).1, 16.);
        assert_eq!(phase(s, [4, 2, 3], 109).1, 0.);
        assert_eq!(phase(s, [4, 2, 3], 130).1, 16.);
    }

    #[test]
    fn exact_real_cogs_swap_at_a_shared_pivot_and_reverse_ratio() {
        let s = &COG_SPEEDUP;
        assert_eq!(phase(s, UPPER_COG, 125).1, -64.);
        assert_eq!(phase(s, UPPER_COG, 235).1, 0.);
        assert_eq!(cog_swap(s, LOWER_COG, 237), Some(([0.,0.4,0.],0.)));
        assert_eq!(cog_swap(s, UPPER_COG, 245), Some(([0.,1.,0.],90.)));
        assert_eq!(cog_swap(s, LOWER_COG, 250), Some(([0.,1.,0.],0.)));
        assert_eq!(cog_swap(s, UPPER_COG, 255), None);
        assert_eq!(cog_swap(s, [3,1,3], 245), None);
        assert_eq!(phase(s, UPPER_COG, 265).1, -16.);
        assert_eq!(phase(s, LOWER_COG, 265).1, 32.);
    }

    #[test]
    fn original_chain_relay_lifts_only_the_authored_two_shafts_before_wrench() {
        let s = &CHAIN_RELAY;
        assert_eq!(phase(s,[0,1,3],49).1,0.);
        assert_eq!(phase(s,[0,1,3],50).1,64.);
        assert_eq!(reveal_track(s,[2,1,0],217.5),Some(([-0.125,0.,0.],0.75)));
        assert_eq!(reveal_track(s,[2,1,1],225.),None);
        assert_eq!(reveal_track(s,[3,3,0],281.),None);
        assert_eq!(phase(s,[3,3,0],292).1,32.);
        assert!(s.steps.iter().any(|step| matches!(step, Step(242,Action::Set([3,1,0],
            "create:encased_chain_drive[axis=y,axis_along_first=false,part=start]")))));
    }

    #[test]
    fn analog_lever_uses_its_real_three_sequences_and_doublewired_lamp_end() {
        let s = &ANALOG_LEVER;
        let p = [2,2,2];
        assert_eq!(analog_value(s,p,113), Some(0.));
        assert!((analog_value(s,p,114).unwrap()-0.2).abs() < 1e-6);
        assert!((analog_value(s,p,150).unwrap() - 6.989967).abs() < 1e-5);
        assert!((analog_value(s,p,257).unwrap()-4.).abs() < 0.01);
        assert!(analog_value(s,p,384).unwrap() > 14.97);
        assert_eq!(analog_value(s,[2,1,2],384),None);
        let wires = s.steps.iter().filter_map(|&Step(t,a)| match a {
            Action::WirePower(pos,power) => Some((t,pos,power)), _ => None,
        }).collect::<Vec<_>>();
        assert_eq!(wires.len(), 30);
        assert_eq!(wires[0], (114,[2,1,1],7));
        assert_eq!(wires[14], (237,[2,1,1],4));
        assert_eq!(wires[15], (336,[2,1,1],15));
        assert_eq!(wires[29], (364,[4,1,1],1));
        assert!(s.steps.iter().any(|step| matches!(step,
            Step(364, Action::Set([4,1,0],"minecraft:redstone_lamp[lit=true]")))));
        assert!(wire_power("minecraft:redstone_lamp[lit=true]", 2).is_none());
        assert!(wire_power("minecraft:redstone_wire[east=none,power=0]", 16).is_none());
    }

    #[test]
    fn speedometer_changes_its_dial_after_placement_and_fourfold_scene_rpm() {
        let s = &SPEEDOMETER;
        let gauge = [2,1,3];
        assert_eq!(dial(s, gauge, 28), 0.);
        assert!((dial(s, gauge, 29) - (0.45 + 2./70.*0.3)*0.125).abs() < 1e-6);
        assert_eq!(phase(s,gauge,128).1,32.);
        assert_eq!(phase(s,gauge,129).1,128.);
        assert_eq!(phase(s,[6,0,2],129).1,-64.);
        assert!((dial(s, gauge, 281) - (0.75 + 28./156.*0.375)).abs() < 1e-6);
        assert_eq!(crate::kinetics::parse("create:speedometer[axis_along_first=true,facing=up]").unwrap().axis,0);
        assert_eq!(power_state("minecraft:comparator[powered=false,facing=south]",true).as_deref(),
            Some("minecraft:comparator[powered=true,facing=south]"));
    }

    #[test]
    fn gearbox_exchanges_axes_for_a_box_and_keeps_authored_relative_ports() {
        let s = &GEARBOX;
        assert_eq!(reveal_track(s, GEARBOX_CENTER, 129.), None);
        assert_eq!(reveal_track(s, GEARBOX_CENTER, 145.), Some(([0.;3], 1.)));
        assert_eq!(reveal_track(s, [3,2,2], 125.), None);
        assert_eq!(reveal_track(s, [3,2,2], 145.), Some(([0.;3], 1.)));
        for (axis, sign, rpm) in GEARBOX_RPM {
            let mut neighbor = GEARBOX_CENTER;
            neighbor[axis] += 2 * sign;
            assert_eq!(phase(s, neighbor, 250).1, rpm);
        }
        assert_eq!(reveal_track(s, [1,2,3], 350.), None);
        assert_eq!(reveal_track(s, [3,2,5], 350.), Some(([0.;3], 1.)));
        assert_eq!(s.steps.iter().filter(|Step(_,a)| matches!(a, Action::RotationDirection(..))).count(), 4);
    }

    #[test]
    fn original_relay_drive_and_two_separate_transmission_ports() {
        let relay = &STORIES[0];
        assert_eq!(phase(relay, [5, 0, 1], 25).1, -32.);
        assert_eq!(phase(relay, [5, 1, 2], 25).1, 64.);
        let side = |s, sign, t| split_port_phase(s, [3, 1, 2], 0, sign, t).unwrap();
        for (index, powered_angle_delta) in [(2, 0.), (3, -9.6)] {
            let s = &STORIES[index];
            assert_eq!(side(s, -1, 104), side(s, 1, 104));
            let d = |sign, t| side(s, sign, t + 1) - side(s, sign, t);
            assert!((d(1, 105) - 9.6).abs() < 0.001);
            assert!((d(-1, 105) - powered_angle_delta).abs() < 0.001);
            assert!((d(-1, 195) - 9.6).abs() < 0.001);
            assert_eq!(side(s, -1, 120), phase(s, [2, 1, 2], 120).0);
            assert_eq!(side(s, 1, 120), phase(s, [4, 1, 2], 120).0);
            assert!(split_port_phase(s, [3, 1, 2], 2, 1, 120).is_none());
        }
        assert!(split_port_phase(relay, [3, 1, 2], 0, 1, 120).is_none());
    }

    #[test]
    fn kinetic_controls_retain_exact_turnaround_ticks() {
        let clutch = &STORIES[2];
        assert_eq!(phase(clutch, [0, 1, 2], 104).1, 32.);
        assert_eq!(phase(clutch, [0, 1, 2], 105).1, 0.);
        assert_eq!(phase(clutch, [5, 1, 2], 105).1, 32.);
        assert_eq!(phase(clutch, [0, 1, 2], 195).1, 32.);
        let gear = &STORIES[3];
        assert_eq!(phase(gear, [1, 1, 2], 104), phase(gear, [4, 1, 2], 104));
        assert_eq!(phase(gear, [1, 1, 2], 105).1, -32.);
        assert_eq!(phase(gear, [1, 1, 2], 255).1, -32.);
        assert_eq!(phase(gear, [1, 1, 2], 315).1, 32.);
        let motor = &STORIES[4];
        assert_eq!(phase(motor, [3, 1, 2], 174).1, -16.);
        assert_eq!(phase(motor, [3, 1, 2], 175).1, -64.);
        let crank = &STORIES[5];
        assert!(!revealed(crank, [2, 2, 2], 14));
        assert_eq!(phase(crank, [1, 3, 3], 122).1, -64.);
        assert_eq!(phase(crank, [1, 3, 3], 167).1, 0.);
        assert_eq!(phase(crank, [1, 3, 3], 189).1, 64.);
        assert_eq!(phase(crank, [1, 3, 3], 234).1, 0.);
    }

    #[test]
    fn generated_deployer_shows_the_source_cycle_and_negative_pulse() {
        let s = at_scene(*choices("create:deployer").unwrap().iter().find(|&&i|i==7).unwrap()).unwrap();
        let pos = [3, 1, 3];
        let at = |t| deployer_offset(s, pos, t).unwrap();
        assert_eq!(s.id, "deployer_redstone");
        assert_eq!(s.ticks, 387);
        assert_eq!(at(31), 0.);
        assert_eq!(at(46), 0.5);
        assert_eq!(at(60), 0.96666706);
        assert_eq!(at(61), 1.);
        assert_eq!(at(92), 0.);
        assert_eq!(at(173), 0.);
        assert!((at(193) - 1. / 3.).abs() < 1e-6);
        assert_eq!(at(213), 1.);
        assert_eq!(at(244), 0.);
        assert_eq!(at(284), 0.);
        assert_eq!(at(287), 0.);
        assert_eq!(at(302), 0.5);
        assert_eq!(at(317), 1.);
        assert_eq!(at(348), 0.);
        assert_eq!(at(s.ticks), 0.);
        assert_eq!(phase(s, [3, 1, 4], 287).1, 32.);
        assert_eq!(phase(s, [2, 0, 5], 287).1, -16.);
        let signal: Vec<_> = s
            .steps
            .iter()
            .filter_map(|s| match s {
                Step(t, Action::Power(_, b)) => Some((*t, *b)),
                _ => None,
            })
            .collect();
        assert_eq!(
            signal,
            [
                (5, false),
                (93, true),
                (173, false),
                (193, true),
                (284, false),
                (287, true)
            ]
        );
        assert_eq!(deployer_offset(s, [1, 1, 3], 46), None);
        assert_eq!(deployer_offset(&STORIES[0], pos, 46), None);
    }

    #[test]
    fn circuits_hold_and_toggle_original_output_without_conflating_the_reset_inputs() {
        let lamp = [0, 1, 2];
        let latch = [2, 1, 2];
        let back = [4, 1, 2];
        let side = [2, 1, 0];
        for story in [&POWERED_LATCH, &POWERED_TOGGLE_LATCH] {
            assert_eq!(story.ticks, 377);
            assert!(story.source_hash().is_some());
            assert!(!revealed(story, latch, 9));
            assert!(revealed(story, latch, 10));
            assert!(revealed(story, lamp, 0));
            assert_eq!(circuit_state(story, lamp, 79), None);
            for (tick, lit) in [
                (80, true),
                (110, true),
                (169, true),
                (170, false),
                (200, false),
                (266, false),
                (267, true),
                (343, true),
                (344, false),
                (377, false),
            ] {
                let state = circuit_state(story, lamp, tick).unwrap();
                let visual = if lit { "true" } else { "false" };
                assert_eq!(crate::kinetics::prop(state, "lit"), Some(visual));
                let state = circuit_state(story, latch, tick).unwrap();
                assert_eq!(crate::kinetics::prop(state, "powering"), Some(visual));
            }
            assert_eq!(
                crate::kinetics::prop(circuit_state(story, back, 110).unwrap(), "powered"),
                Some("false")
            );
            assert_eq!(
                story
                    .steps
                    .iter()
                    .filter_map(|Step(t, a)| match a {
                        Action::Hands(40, _) => Some(*t),
                        _ => None,
                    })
                    .collect::<Vec<_>>(),
                [260, 337]
            );
        }
        assert_eq!(choices("create:powered_latch"), Some(&[8][..]));
        assert_eq!(choices("create:powered_toggle_latch"), Some(&[9][..]));
        assert_eq!(
            crate::kinetics::prop(circuit_state(&POWERED_LATCH, side, 170).unwrap(), "powered"),
            Some("true")
        );
        assert_eq!(
            crate::kinetics::prop(circuit_state(&POWERED_LATCH, back, 170).unwrap(), "powered"),
            Some("false")
        );
        assert_eq!(circuit_state(&POWERED_TOGGLE_LATCH, side, 170), None);
        assert_eq!(
            crate::kinetics::prop(
                circuit_state(&POWERED_TOGGLE_LATCH, back, 170).unwrap(),
                "powered"
            ),
            Some("true")
        );
    }

    #[test]
    fn template_rejects_non_gzip_and_outside_resource_graph() {
        assert!(Loaded::resolve(b"untrusted", |_| None).is_none());
        assert!(
            STORIES
                .iter()
                .all(|s| s.resource.starts_with("create:ponder/")
                    && s.resource.ends_with(".nbt")
                    && !s.resource.contains(".."))
        );
    }
}
