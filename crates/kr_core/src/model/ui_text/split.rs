/// Messages for split.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitText {
    SplitChooserTitle,
    SplitColumns,
    SplitRows,
    SplitGrid,
    SplitCreate,
    SplitWideLeft,
    SplitWideRight,
    SplitWideCenter,
    SplitMainLeft,
    SplitMainRight,
    SplitMainTop,
    SplitMainBottom,
    SplitSnapLayouts,
    SplitPanePosition { position: usize, total: usize },
}

impl SplitText {
    /// The stable Fluent message identifier.
    #[must_use]
    pub const fn fluent_id(self) -> &'static str {
        match self {
            Self::SplitChooserTitle => "split-chooser-title",
            Self::SplitColumns => "split-columns",
            Self::SplitRows => "split-rows",
            Self::SplitGrid => "split-grid",
            Self::SplitCreate => "split-create",
            Self::SplitWideLeft => "split-wide-left",
            Self::SplitWideRight => "split-wide-right",
            Self::SplitWideCenter => "split-wide-center",
            Self::SplitMainLeft => "split-main-left",
            Self::SplitMainRight => "split-main-right",
            Self::SplitMainTop => "split-main-top",
            Self::SplitMainBottom => "split-main-bottom",
            Self::SplitSnapLayouts => "split-snap-layouts",
            Self::SplitPanePosition { .. } => "split-pane-position",
        }
    }
}
