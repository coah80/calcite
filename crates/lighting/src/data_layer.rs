use std::borrow::Cow;
use std::ops::Index;
use std::sync::{Arc, LazyLock};

pub const LAYER_BYTES: usize = 2048;
const PLANE_BYTES: usize = 128;
type Plane = [u8; PLANE_BYTES];
type Bytes = [u8; LAYER_BYTES];

#[derive(Debug)]
pub struct Planes {
    full: u16,
    mixed: u16,
    data: Box<[Plane]>,
}

impl Planes {
    fn pack(bytes: &Bytes) -> Option<Self> {
        let mut full = 0u16;
        let mut mixed = 0u16;
        let planes = bytes.as_chunks::<PLANE_BYTES>().0;
        for (y, plane) in planes.iter().enumerate() {
            if *plane == [255; PLANE_BYTES] {
                full |= 1 << y;
            } else if *plane != [0; PLANE_BYTES] {
                mixed |= 1 << y;
            }
        }
        let count = mixed.count_ones() as usize;
        if count > 14 {
            return None;
        }
        let mut data = Vec::with_capacity(count);
        let mut remaining = mixed;
        while remaining != 0 {
            data.push(planes[remaining.trailing_zeros() as usize]);
            remaining &= remaining - 1;
        }
        Some(Self { full, mixed, data: data.into_boxed_slice() })
    }

    fn expand(&self) -> Bytes {
        let mut bytes = [0; LAYER_BYTES];
        for (y, plane) in bytes.as_chunks_mut::<PLANE_BYTES>().0.iter_mut().enumerate() {
            *plane = self[y];
        }
        bytes
    }
}

impl Index<usize> for Planes {
    type Output = Plane;

    fn index(&self, y: usize) -> &Plane {
        let bit = 1u16 << y;
        if self.mixed & bit != 0 {
            &self.data[(self.mixed & (bit - 1)).count_ones() as usize]
        } else if self.full & bit != 0 {
            &[255; PLANE_BYTES]
        } else {
            &[0; PLANE_BYTES]
        }
    }
}

#[derive(Clone, Debug)]
pub struct DataLayer(Storage);

#[derive(Clone, Debug)]
enum Storage {
    Fill(u8),
    Dense(Arc<Bytes>),
    Packed(Arc<Planes>),
}

impl PartialEq for DataLayer {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Storage::Fill(a), Storage::Fill(b)) => a == b,
            (Storage::Fill(_), _) | (_, Storage::Fill(_)) => false,
            _ => (0..16).all(|y| self.plane(y) == other.plane(y)),
        }
    }
}

impl Eq for DataLayer {}

impl Default for DataLayer {
    fn default() -> Self {
        DataLayer::filled(0)
    }
}

impl DataLayer {
    pub fn filled(value: u8) -> DataLayer {
        Self(Storage::Fill(value))
    }

    pub fn from_bytes(bytes: Bytes) -> DataLayer {
        Self::from_shared(Arc::new(bytes))
    }

    pub fn from_shared(bytes: Arc<Bytes>) -> DataLayer {
        Self(Storage::Dense(bytes))
    }

    pub fn shared(&self) -> Arc<Bytes> {
        match &self.0 {
            Storage::Dense(bytes) => Arc::clone(bytes),
            Storage::Fill(value) => Arc::clone(filled_array(*value)),
            Storage::Packed(planes) => Arc::new(planes.expand()),
        }
    }

    pub fn packed(&self) -> Option<&Arc<Planes>> {
        match &self.0 {
            Storage::Packed(planes) => Some(planes),
            _ => None,
        }
    }

    pub fn plane(&self, y: usize) -> &Plane {
        match &self.0 {
            Storage::Dense(bytes) => &bytes.as_chunks::<PLANE_BYTES>().0[y],
            Storage::Fill(value) => &filled_array(*value).as_chunks::<PLANE_BYTES>().0[y],
            Storage::Packed(planes) => &planes[y],
        }
    }

    pub(crate) fn compact(&mut self) {
        let Storage::Dense(data) = &self.0 else { return };
        let first = data[0];
        if first >> 4 == first & 15 {
            let filled = filled_array(first);
            if Arc::ptr_eq(data, filled) {
                return;
            }
            if **data == **filled {
                self.0 = Storage::Dense(Arc::clone(filled));
                return;
            }
        }
        if let Some(planes) = Planes::pack(data) {
            self.0 = Storage::Packed(Arc::new(planes));
        }
    }

    pub fn get(&self, x: i32, y: i32, z: i32) -> u8 {
        self.get_index((y << 8 | z << 4 | x) as usize)
    }

    pub fn set(&mut self, x: i32, y: i32, z: i32, value: u8) {
        self.set_index((y << 8 | z << 4 | x) as usize, value);
    }

    pub(crate) fn get_index(&self, index: usize) -> u8 {
        let byte = match &self.0 {
            Storage::Fill(value) => return *value,
            Storage::Dense(data) => data[index >> 1],
            Storage::Packed(planes) => planes[index >> 8][(index >> 1) & 127],
        };
        byte >> (4 * (index & 1)) & 15
    }

    pub(crate) fn set_index(&mut self, index: usize, value: u8) {
        write_nibble(self.data_mut(), index, value);
    }

    pub fn fill(&mut self, value: u8) {
        self.0 = Storage::Fill(value);
    }

    pub(crate) fn set_all(&mut self, value: u8) {
        self.0 = Storage::Dense(Arc::clone(filled_array(value)));
    }

    pub(crate) fn set_column(&mut self, x: i32, z: i32, from_y: i32, to_y: i32, value: u8) {
        let data = self.data_mut();
        for y in from_y..=to_y {
            write_nibble(data, (y << 8 | z << 4 | x) as usize, value);
        }
    }

    pub fn data_mut(&mut self) -> &mut Bytes {
        if !matches!(self.0, Storage::Dense(_)) {
            self.0 = Storage::Dense(Arc::new(self.to_bytes()));
        }
        let Storage::Dense(bytes) = &mut self.0 else { unreachable!() };
        Arc::make_mut(bytes)
    }

    pub fn to_bytes(&self) -> Bytes {
        match &self.0 {
            Storage::Dense(bytes) => **bytes,
            Storage::Fill(value) => [value | value << 4; LAYER_BYTES],
            Storage::Packed(planes) => planes.expand(),
        }
    }

    pub fn raw(&self) -> Option<Cow<'_, Bytes>> {
        match &self.0 {
            Storage::Dense(bytes) => Some(Cow::Borrowed(bytes.as_ref())),
            Storage::Fill(_) => None,
            Storage::Packed(planes) => Some(Cow::Owned(planes.expand())),
        }
    }

    pub fn is_definitely_filled_with(&self, value: u8) -> bool {
        matches!(self.0, Storage::Fill(fill) if fill == value)
    }

    pub fn is_empty(&self) -> bool {
        self.is_definitely_filled_with(0)
    }

    pub(crate) fn repeat_first_plane(&self) -> DataLayer {
        if matches!(self.0, Storage::Fill(_)) {
            return self.clone();
        }
        let mut bytes = [0; LAYER_BYTES];
        let first = self.plane(0);
        for plane in bytes.as_chunks_mut::<PLANE_BYTES>().0 {
            *plane = *first;
        }
        DataLayer::from_bytes(bytes)
    }
}

fn filled_array(value: u8) -> &'static Arc<Bytes> {
    static FILLED: LazyLock<[Arc<Bytes>; 16]> =
        LazyLock::new(|| std::array::from_fn(|value| Arc::new([(value as u8) * 17; LAYER_BYTES])));
    &FILLED[usize::from(value & 15)]
}

fn write_nibble(data: &mut Bytes, index: usize, value: u8) {
    let shift = 4 * (index & 1);
    let byte = &mut data[index >> 1];
    *byte = *byte & !(15 << shift) | (value & 15) << shift;
}
