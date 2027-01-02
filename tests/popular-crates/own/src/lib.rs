//! What a program in Nozomi needs a macro of another crate for.

bitflags::bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Rights: u32 {
        const READ = 1;
        const WRITE = 2;
    }
}

static DAYS: phf::Map<&'static str, u32> = phf::phf_map! { "mon" => 1, "tue" => 2 };

pub fn day(name: &str) -> Option<u32> {
    DAYS.get(name).copied()
}

#[async_trait::async_trait]
pub trait Waits {
    async fn ready(&self) -> String;
}

pub struct Kettle {
    pub cups: u32,
}

#[async_trait::async_trait]
impl Waits for Kettle {
    async fn ready(&self) -> String {
        format!("{} cups", self.cups)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, serde_repr::Serialize_repr, serde_repr::Deserialize_repr)]
#[repr(u8)]
pub enum Size {
    Small = 1,
    Large = 3,
}

pub fn sold(name: &str, count: u32) {
    tracing::info!(name, count, "sold");
}
