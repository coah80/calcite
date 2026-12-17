use calcite_physics::{VoxelShape, create, or, shape_fields};

use super::location::illegal;
use crate::vm::{Data, Execution, Member, Result, Value};

pub(super) const SHAPES: &str = "net/minecraft/world/phys/shapes/Shapes";
pub(super) const VOXEL: &str = "net/minecraft/world/phys/shapes/VoxelShape";

impl Execution<'_> {
    fn wrap_shape(&mut self, shape: VoxelShape) -> Result<Value> {
        let boxes = shape
            .boxes()
            .map(|area| self.bounding_box(area))
            .collect::<Result<_>>()?;
        self.allocate(VOXEL, Data::Values(boxes))
    }

    fn read_shape(&self, value: Value) -> Result<VoxelShape> {
        let mut shape = VoxelShape::empty();
        for &item in self.vm.heap.values(value)?.iter() {
            let bounds = self.bounds_of(item)?;
            shape = or(&shape, &create(bounds.min, bounds.max));
        }
        Ok(shape)
    }

    pub(crate) fn shape_field(&mut self, member: Member<'_>, write: Option<Value>) -> Result<Option<Value>> {
        let field = match (member.class, member.name) {
            ("net/minecraft/world/level/block/BambooStalkBlock", "SHAPE_COLLISION") => {
                &shape_fields::BAMBOO_COLLISION
            }
            (
                "net/minecraft/world/level/block/PointedDripstoneBlock",
                "REQUIRED_SPACE_TO_DRIP_THROUGH_NON_SOLID_BLOCK",
            ) => &shape_fields::DRIP_SPACE,
            _ => return Ok(None),
        };
        let class = self.vm.heap.class_object(self.owner, member.class)?;
        let key = format!("static:{}", member.name);
        let value = if let Some(value) = write {
            field.set(Some(self.read_shape(value)?));
            value
        } else if let Some(value) = self.object(class)?.get(&key) {
            return Ok(Some(value));
        } else {
            self.wrap_shape(field.get())?
        };
        self.put(class, &key, value)?;
        Ok(Some(value))
    }

    pub(super) fn shape_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Option<Value>> {
        let shape = match (m.class, m.name, args) {
            (SHAPES, "box" | "create", [a, b, c, d, e, f]) => {
                let min = [a.number()?, b.number()?, c.number()?];
                let max = [d.number()?, e.number()?, f.number()?];
                if (0..3).any(|i| !min[i].is_finite() || !max[i].is_finite() || m.name == "box" && min[i] > max[i])
                {
                    return Err(illegal("invalid shape bounds"));
                }
                create(min, max)
            }
            (SHAPES, "empty", []) => VoxelShape::empty(),
            (SHAPES, "block", []) => VoxelShape::block(),
            (VOXEL, "isEmpty", []) => return Ok(Some(self.vm.heap.values(this)?.is_empty().into())),
            (VOXEL, "move", [x, y, z]) => self.read_shape(this)?.moved([x.number()?, y.number()?, z.number()?]),
            _ => return Ok(None),
        };
        self.wrap_shape(shape).map(Some)
    }
}
