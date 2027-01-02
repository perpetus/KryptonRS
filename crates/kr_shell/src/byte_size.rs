//! Sizes of downloads in words.

/// Rounds to whole megabytes, and to a tenth of a gigabyte.
pub(crate) fn format_bytes(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * MB;
    #[expect(
        clippy::cast_precision_loss,
        reason = "download byte sizes are formatted for human display only"
    )]
    let size = bytes as f64;
    if size >= GB {
        format!("{:.1} GB", size / GB)
    } else if size >= MB {
        format!("{:.0} MB", size / MB)
    } else {
        format!("{} KB", bytes / 1024)
    }
}
