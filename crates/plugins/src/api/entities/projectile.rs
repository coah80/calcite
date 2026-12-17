use crate::java::arg;
use crate::vm::{Execution, Member, Result, Value};
use crate::ProjectileChange;

pub(super) fn method(name: &str) -> bool {
    matches!(name, "getShooter" | "setShooter" | "getOwnerUniqueId" | "doesBounce" | "setBounce"
        | "hasLeftShooter" | "setHasLeftShooter" | "hasBeenShot" | "setHasBeenShot")
}

impl Execution<'_> {
    pub(super) fn projectile_api(&mut self, m: Member<'_>, this: Value, args: &[Value]) -> Result<Value> {
        use Value::Null;
        let id = self.id(this)?;
        let state = self.server()?.projectile(id);
        let change = match m.name {
            "getShooter" => {
                if let Some(owner) = state.and_then(|s| s.owner) {
                    if let Some(entity) = self.server()?.entity(owner).filter(|e| e.living) {
                        return self.entity_object(entity);
                    }
                    return Ok(Null);
                }
                return Ok(self.field(this, "projectileSource"));
            }
            "getOwnerUniqueId" => return match state.and_then(|s| s.owner) {
                Some(uuid) => self.uuid(uuid),
                None => Ok(Null),
            },
            "doesBounce" => return Ok(self.field(this, "bounce").truth().into()),
            "setBounce" => {
                self.put(this, "bounce", arg(args, 0)?)?;
                return Ok(Null);
            }
            "hasLeftShooter" => return Ok(state.is_some_and(|s| s.left_owner).into()),
            "hasBeenShot" => return Ok(state.is_some_and(|s| s.shot).into()),
            "setHasLeftShooter" => ProjectileChange::LeftOwner(arg(args, 0)?.truth()),
            "setHasBeenShot" => ProjectileChange::Shot(arg(args, 0)?.truth()),
            "setShooter" => {
                let source = arg(args, 0)?;
                let owner = if self.is_instance(source, "org/bukkit/entity/LivingEntity")? {
                    Some(self.id(source)?)
                } else { None };
                ProjectileChange::Shooter(owner)
            }
            _ => unreachable!(),
        };
        if !self.server_mut()?.change_projectile(id, change) {
            return Err(crate::api::location::illegal("projectile or shooter unavailable"));
        }
        if let ProjectileChange::Shooter(owner) = change {
            self.put(this, "projectileSource", if owner.is_none() { arg(args, 0)? } else { Null })?;
        }
        Ok(Null)
    }
}
