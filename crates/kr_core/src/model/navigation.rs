/// Security status reported by the browser for the active page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum SecurityLevel {
    #[default]
    None = 0,
    Secure = 1,
    Info = 2,
    Warning = 3,
    Dangerous = 4,
}

/// Controls and address data for the active page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NavState {
    pub can_go_back: bool,
    pub can_go_forward: bool,
    pub is_loading: bool,
    pub security: SecurityLevel,
    pub display_text: String,
    pub full_url: String,
}

/// An intent for the active browser page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum NavCommand {
    Back = 0,
    Forward = 1,
    Reload = 2,
    Stop = 3,
    Home = 4,
}

/// Where a URL should open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Disposition {
    CurrentTab = 0,
    NewTab = 1,
    NewBackgroundTab = 2,
    NewWindow = 3,
}
