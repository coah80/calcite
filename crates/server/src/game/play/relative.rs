#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Relatives(i32);

const POSITION: [i32; 3] = [1, 2, 4];
const Y_ROT: i32 = 8;
const X_ROT: i32 = 16;
const DELTA: [i32; 3] = [32, 64, 128];
const ROTATE_DELTA: i32 = 256;

impl Relatives {
    pub const NONE: Relatives = Relatives(0);
    pub const ROTATION: Relatives = Relatives(Y_ROT | X_ROT);
    pub const DELTA: Relatives = Relatives(DELTA[0] | DELTA[1] | DELTA[2] | ROTATE_DELTA);

    pub fn position(axes: [bool; 3]) -> Relatives {
        Relatives(flags(axes, POSITION))
    }

    pub fn direction(axes: [bool; 3]) -> Relatives {
        Relatives(flags(axes, DELTA))
    }

    pub fn rotation(y_rot: bool, x_rot: bool) -> Relatives {
        Relatives(flags([y_rot, x_rot], [Y_ROT, X_ROT]))
    }

    pub fn union(self, other: Relatives) -> Relatives {
        Relatives(self.0 | other.0)
    }

    pub fn from_bits(bits:i32)->Option<Relatives>{
        (0..512).contains(&bits).then_some(Relatives(bits))
    }

    pub fn bits(self) -> i32 {
        self.0
    }

    pub fn has_position(self, axis: usize) -> bool {
        self.0 & POSITION[axis] != 0
    }

    pub fn has_delta(self, axis: usize) -> bool {
        self.0 & DELTA[axis] != 0
    }

    pub fn rotates_delta(self) -> bool {
        self.0 & ROTATE_DELTA != 0
    }

    pub fn has_y_rot(self) -> bool {
        self.0 & Y_ROT != 0
    }

    pub fn has_x_rot(self) -> bool {
        self.0 & X_ROT != 0
    }
}

fn flags<const N: usize>(set: [bool; N], bits: [i32; N]) -> i32 {
    set.iter().zip(bits).filter(|(on, _)| **on).fold(0, |all, (_, bit)| all | bit)
}
