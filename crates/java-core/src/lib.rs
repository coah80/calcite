pub mod base64;
pub mod character;
mod character_name;
pub use character_name::{character_name,code_point_of};
pub mod crc32c;
pub mod decimal_format;
mod growing_hash_set;
pub mod gson;
pub mod hash;
pub mod mutf8;
pub mod number;
pub mod open_hash_map;
pub mod properties;
pub mod uri;
mod url;
pub mod uuid;

pub use growing_hash_set::GrowingHashSet;
pub use hash::string_hash;
pub use open_hash_map::JavaHash;
pub use url::url_encode;

#[derive(Debug,Clone,PartialEq,Eq)]
pub struct ProfileProperty{
    pub name:String,
    pub value:String,
    pub signature:Option<String>,
}
