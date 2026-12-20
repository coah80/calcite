use crate::api::enums::SLOT;
use crate::api::location::illegal;
use crate::java::arg;
use crate::vm::{Execution, Member, Result, Value};
use calcite_nbt::{Compound, Tag};

const STAND: &str = "org/bukkit/craftbukkit/entity/CraftArmorStand";
const LOCKS: [&str; 3] = ["ADDING_OR_CHANGING", "REMOVING_OR_CHANGING", "ADDING"];
use crate::api::inventory::equipment::SLOTS;
const HANDS: [i32; 2] = [0, 5];
const POSE: &str = "Pose";
const POSES: [(&str, &str, [f32; 3]); 6] = [
    ("HeadPose", "Head", [0., 0., 0.]),
    ("BodyPose", "Body", [0., 0., 0.]),
    ("LeftArmPose", "LeftArm", [-10., 0., -10.]),
    ("RightArmPose", "RightArm", [-15., 0., 10.]),
    ("LeftLegPose", "LeftLeg", [-1., 0., -1.]),
    ("RightLegPose", "RightLeg", [1., 0., 1.]),
];
const FLAGS: [(&str, &str, bool); 5] = [
    ("Arms", "ShowArms", false),
    ("BasePlate", "NoBasePlate", true),
    ("Small", "Small", false),
    ("Marker", "Marker", false),
    ("Visible", "Invisible", true),
];
const TICK_OVERRIDE: &str = "Paper.CanTickOverride";
const DISABLED: &str = "DisabledSlots";

fn pose_degrees(radians: [f64; 3]) -> [f32; 3] {
    radians.map(|angle| angle.to_degrees() as f32)
}

fn pose_radians(degrees: [f32; 3]) -> [f64; 3] {
    degrees.map(|angle| f64::from(angle).to_radians())
}

fn lock_bit(slot: i32, lock: i32) -> i32 {
    1 << (slot + lock * 8)
}

fn disabled_mask(slot: i32) -> i32 {
    if slot == HANDS[1] {
        0
    } else {
        lock_bit(slot, 0) | lock_bit(slot, 1) | lock_bit(slot, 2)
    }
}

fn slot_disabled(mask: i32, slot: i32, arms: bool) -> bool {
    mask & lock_bit(slot, 0) != 0 || HANDS.contains(&slot) && !arms
}

fn stored_pose(data: &Compound, key: &str, default: [f32; 3]) -> [f32; 3] {
    let Some(values) = data
        .compound(POSE)
        .and_then(|pose| pose.list(key))
        .filter(|values| values.len() == 3)
    else {
        return default;
    };
    [0, 1, 2].map(|index| values[index].float_value().unwrap_or(0.))
}

impl Execution<'_> {
    fn lock_type(&self, value: Value) -> Result<i32> {
        if value == Value::Null {
            return Err(illegal("LockType cannot be null"));
        }
        let name = self.text(value)?;
        LOCKS
            .iter()
            .position(|&lock| lock == name)
            .map(|index| index as i32)
            .ok_or_else(|| illegal(format!("unknown lock type {name}")))
    }

    pub(super) fn armor_stand_api(
        &mut self,
        m: Member<'_>,
        this: Value,
        args: &[Value],
    ) -> Result<Option<Value>> {
        if !matches!(self.vm.heap.class(this), Ok(STAND)) {
            return Ok(None);
        }
        let set = args.len() == 1 && m.name.starts_with("set");
        let first = || arg(args, 0);
        let property = ["set", "get", "has", "is"]
            .iter()
            .find_map(|prefix| m.name.strip_prefix(prefix))
            .unwrap_or(m.name);
        let id = self.id(this)?;
        if args.len() <= 1
            && let Some(&(_, key, inverted)) = FLAGS
                .iter()
                .find(|entry| entry.0 == property && !m.name.starts_with("get"))
        {
            if set {
                return self
                    .set_entity_tag(id, key, Tag::Byte(i8::from(first()?.truth() != inverted)))
                    .map(Some);
            }
            if !args.is_empty() {
                return Ok(None);
            }
            return Ok(Some(
                (self.entity_tags(id)?.boolean(key).unwrap_or(false) != inverted).into(),
            ));
        }
        if let Some(&(_, key, default)) = POSES.iter().find(|entry| entry.0 == property) {
            if set {
                let angle = first()?;
                if angle == Value::Null {
                    return Err(illegal("pose cannot be null"));
                }
                let radians = [
                    self.field(angle, "x").double()?,
                    self.field(angle, "y").double()?,
                    self.field(angle, "z").double()?,
                ];
                let mut pose = Compound::new();
                pose.insert(
                    key.into(),
                    Tag::List(pose_degrees(radians).map(Tag::Float).to_vec()),
                );
                return self
                    .edit_entity(id, crate::EntityEdit::Merge(POSE, pose))
                    .map(Some);
            }
            if !args.is_empty() {
                return Ok(None);
            }
            let degrees = stored_pose(&self.entity_tags(id)?, key, default);
            return self.euler_angle(pose_radians(degrees)).map(Some);
        }
        let result = match (m.name, args.len()) {
            ("setDisabledSlots", 1) => {
                let mut mask = 0;
                for &slot in self.vm.heap.values(first()?)?.iter() {
                    mask |= disabled_mask(self.equipment_slot(slot)? as i32);
                }
                return self.set_entity_tag(id, DISABLED, Tag::Int(mask)).map(Some);
            }
            ("getDisabledSlots", 0) => {
                let data = self.entity_tags(id)?;
                let (mask, arms) = (
                    data.int(DISABLED).unwrap_or(0),
                    data.boolean("ShowArms").unwrap_or(false),
                );
                let mut disabled = Vec::new();
                for (name, slot) in SLOTS {
                    if slot_disabled(mask, slot as i32, arms) {
                        disabled.push(self.enum_value(SLOT, name)?);
                    }
                }
                self.set(disabled)?
            }
            ("isSlotDisabled", 1) => {
                let slot = self.equipment_slot(first()?)? as i32;
                let data = self.entity_tags(id)?;
                slot_disabled(
                    data.int(DISABLED).unwrap_or(0),
                    slot,
                    data.boolean("ShowArms").unwrap_or(false),
                )
                .into()
            }
            ("addEquipmentLock" | "removeEquipmentLock" | "hasEquipmentLock", 2) => {
                let bit = lock_bit(
                    self.equipment_slot(args[0])? as i32,
                    self.lock_type(args[1])?,
                );
                let mask = self.entity_tags(id)?.int(DISABLED).unwrap_or(0);
                match m.name {
                    "hasEquipmentLock" => (mask & bit != 0).into(),
                    "addEquipmentLock" => {
                        return self
                            .set_entity_tag(id, DISABLED, Tag::Int(mask | bit))
                            .map(Some);
                    }
                    _ => {
                        return self
                            .set_entity_tag(id, DISABLED, Tag::Int(mask & !bit))
                            .map(Some);
                    }
                }
            }
            ("canMove", 0) => self
                .server()?
                .armor_stand_can_move(id)
                .ok_or_else(super::runtime::unavailable)?
                .into(),
            ("setCanMove", 1) => {
                let can_move = first()?.truth();
                if !self.server_mut()?.set_armor_stand_can_move(id, can_move) {
                    return Err(super::runtime::unavailable());
                }
                Value::Null
            }
            ("canTick", 0) => self
                .entity_tags(id)?
                .boolean(TICK_OVERRIDE)
                .unwrap_or(true)
                .into(),
            ("setCanTick", 1) => {
                return self
                    .set_entity_tag(id, TICK_OVERRIDE, Tag::Byte(i8::from(first()?.truth())))
                    .map(Some);
            }
            _ => return Ok(None),
        };
        Ok(Some(result))
    }
}
