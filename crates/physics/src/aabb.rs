use calcite_data::Direction;

use crate::java::lerp;
use calcite_math::{java_max, java_min};
use crate::shape::EPSILON;
use crate::vec::{add, scale};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Aabb {
    #[inline]
    pub fn new(first: [f64; 3], second: [f64; 3]) -> Aabb {
        Aabb {
            min: each(|axis| java_min(first[axis], second[axis])),
            max: each(|axis| java_max(first[axis], second[axis])),
        }
    }

    #[inline]
    pub fn of_block([x, y, z]: [i32; 3]) -> Aabb {
        Aabb::new([f64::from(x), f64::from(y), f64::from(z)], [f64::from(x + 1), f64::from(y + 1), f64::from(z + 1)])
    }

    #[inline]
    pub fn of_body([x, y, z]: [f64; 3], width: f32, height: f32) -> Aabb {
        let half = f64::from(width / 2.0);
        Aabb::new([x - half, y, z - half], [x + half, y + f64::from(height), z + half])
    }

    #[inline]
    pub fn moved(&self, delta: [f64; 3]) -> Aabb {
        Aabb::new(each(|axis| self.min[axis] + delta[axis]), each(|axis| self.max[axis] + delta[axis]))
    }

    #[inline]
    pub fn moved_to_block(&self, [x, y, z]: [i32; 3]) -> Aabb {
        self.moved([f64::from(x), f64::from(y), f64::from(z)])
    }

    #[inline]
    pub fn expand_towards(&self, delta: [f64; 3]) -> Aabb {
        let (mut min, mut max) = (self.min, self.max);
        for axis in 0..3 {
            if delta[axis] < 0.0 {
                min[axis] += delta[axis];
            } else if delta[axis] > 0.0 {
                max[axis] += delta[axis];
            }
        }
        Aabb::new(min, max)
    }

    #[inline]
    pub fn contract(&self, delta: [f64; 3]) -> Aabb {
        let (mut min, mut max) = (self.min, self.max);
        for axis in 0..3 {
            if delta[axis] < 0.0 {
                min[axis] -= delta[axis];
            } else if delta[axis] > 0.0 {
                max[axis] -= delta[axis];
            }
        }
        Aabb::new(min, max)
    }

    #[inline]
    pub fn inflate(&self, amount: [f64; 3]) -> Aabb {
        Aabb::new(each(|axis| self.min[axis] - amount[axis]), each(|axis| self.max[axis] + amount[axis]))
    }

    #[inline]
    pub fn deflate(&self, amount: f64) -> Aabb {
        self.inflate([-amount; 3])
    }

    #[inline]
    pub fn intersect(&self, other: &Aabb) -> Aabb {
        Aabb::new(
            each(|axis| java_max(self.min[axis], other.min[axis])),
            each(|axis| java_min(self.max[axis], other.max[axis])),
        )
    }

    #[inline]
    pub fn minmax(&self, other: &Aabb) -> Aabb {
        Aabb::new(
            each(|axis| java_min(self.min[axis], other.min[axis])),
            each(|axis| java_max(self.max[axis], other.max[axis])),
        )
    }

    #[inline]
    pub fn intersects(&self, other: &Aabb) -> bool {
        (0..3).all(|axis| self.min[axis] < other.max[axis] && self.max[axis] > other.min[axis])
    }

    #[inline]
    pub fn contains(&self, point: [f64; 3]) -> bool {
        (0..3).all(|axis| point[axis] >= self.min[axis] && point[axis] < self.max[axis])
    }

    #[inline]
    pub fn size_along(&self, axis: usize) -> f64 {
        self.max[axis] - self.min[axis]
    }

    #[inline]
    pub fn size(&self) -> f64 {
        (self.size_along(0) + self.size_along(1) + self.size_along(2)) / 3.0
    }

    #[inline]
    pub fn center(&self) -> [f64; 3] {
        each(|axis| lerp(0.5, self.min[axis], self.max[axis]))
    }

    #[inline]
    pub fn has_nan(&self) -> bool {
        self.min.iter().chain(&self.max).any(|value| value.is_nan())
    }

    #[inline]
    pub fn distance_to_sqr(&self, point: [f64; 3]) -> f64 {
        let delta = each(|axis| java_max(java_max(self.min[axis] - point[axis], point[axis] - self.max[axis]), 0.0));
        delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]
    }

    #[inline]
    pub fn clip(&self, from: [f64; 3], to: [f64; 3]) -> Option<[f64; 3]> {
        self.clip_face(from,to).map(|(point,_)|point)
    }

    pub fn clip_face(&self,from:[f64;3],to:[f64;3])->Option<([f64;3],Direction)>{
        let delta = each(|axis| to[axis] - from[axis]);
        let mut scale_reached = 1.0;
        let face=clip_direction(self, from, &mut scale_reached, None, delta)?;
        Some((add(from, scale(delta, scale_reached)),face))
    }
}

pub(crate) fn clip_direction(
    area: &Aabb,
    from: [f64; 3],
    scale_reached: &mut f64,
    mut direction: Option<Direction>,
    delta: [f64; 3],
) -> Option<Direction> {
    const FACES: [[Direction; 2]; 3] =
        [[Direction::West, Direction::East], [Direction::Down, Direction::Up], [Direction::North, Direction::South]];
    for axis in 0..3 {
        let (b, c) = ((axis + 1) % 3, (axis + 2) % 3);
        let (plane, face) = if delta[axis] > EPSILON {
            (area.min[axis], FACES[axis][0])
        } else if delta[axis] < -EPSILON {
            (area.max[axis], FACES[axis][1])
        } else {
            continue;
        };
        let reach = (plane - from[axis]) / delta[axis];
        let at_b = from[b] + reach * delta[b];
        let at_c = from[c] + reach * delta[c];
        if 0.0 < reach
            && reach < *scale_reached
            && area.min[b] - EPSILON < at_b
            && at_b < area.max[b] + EPSILON
            && area.min[c] - EPSILON < at_c
            && at_c < area.max[c] + EPSILON
        {
            *scale_reached = reach;
            direction = Some(face);
        }
    }
    direction
}

#[inline(always)]
fn each(value: impl Fn(usize) -> f64) -> [f64; 3] {
    [value(0), value(1), value(2)]
}
