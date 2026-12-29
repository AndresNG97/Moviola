pub mod capture;
pub mod clips;
pub mod editor;
pub mod settings;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Clips,
    Capture,
    Settings,
}

impl Page {
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "clips" => Self::Clips,
            "capture" => Self::Capture,
            "settings" => Self::Settings,
            _ => return None,
        })
    }
}
