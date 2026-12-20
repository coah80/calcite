mod fluid;
mod noise_based;

use calcite_data::BlockState;

use crate::compile::Function;
use crate::context::SamplerContext;
use crate::random_state::RandomState;
use crate::volume::Volume;

pub use fluid::{FluidPicker, FluidStatus};
use noise_based::NoiseBasedAquifer;

pub enum Aquifer {
    Disabled(FluidPicker),
    NoiseBased(Box<NoiseBasedAquifer>),
}

impl Aquifer {
    pub fn new(state: &RandomState, ctx: &mut SamplerContext, picker: FluidPicker, volume: &Volume) -> Aquifer {
        match state.aquifers() {
            None => Aquifer::Disabled(picker),
            Some(&functions) => Aquifer::NoiseBased(Box::new(NoiseBasedAquifer::new(state, ctx, functions, picker, volume))),
        }
    }

    pub(crate) fn uniform_fluid(&self, cell: &Volume) -> Option<BlockState> {
        let picker = match self {
            Aquifer::Disabled(picker) => picker,
            Aquifer::NoiseBased(aquifer) => aquifer.global_picker(cell.min_y)?,
        };
        let at = |y| picker.compute_fluid(cell.min_x, y, cell.min_z).at(y);
        let bottom = at(cell.min_y);
        (bottom == at(cell.max_y())).then_some(bottom)
    }

    #[inline]
    pub fn compute_substance(
        &mut self,
        state: &RandomState,
        ctx: &mut SamplerContext,
        [x, y, z]: [i32; 3],
        density: f64,
    ) -> Option<BlockState> {
        match self {
            Aquifer::Disabled(_) if density > 0.0 => None,
            Aquifer::Disabled(picker) => Some(picker.compute_fluid(x, y, z).at(y)),
            Aquifer::NoiseBased(aquifer) => aquifer.compute_substance(&mut Samplers { state, ctx }, [x, y, z], density),
        }
    }

    pub fn should_schedule_fluid_update(&self) -> bool {
        match self {
            Aquifer::Disabled(_) => false,
            Aquifer::NoiseBased(aquifer) => aquifer.should_schedule_fluid_update(),
        }
    }
}

struct Samplers<'s, 'c, 'a> {
    state: &'s RandomState,
    ctx: &'c mut SamplerContext<'a>,
}

impl Samplers<'_, '_, '_> {
    fn sample(&mut self, function: Function, x: i32, y: i32, z: i32) -> f32 {
        self.state.sample(self.ctx, function, x, y, z)
    }
}

