//! A standalone KryptonRS window, fed by a fake browser instead of Krypton.

#[cfg(feature = "backdrop-spike")]
mod backdrop_spike;
mod fake_assistant;
mod fake_browser;
mod fake_folders;
mod fake_library;
mod fake_settings;
mod fake_sync;
mod options;
mod preview_shell;
mod sample_views;

use std::{path::PathBuf, sync::Arc};

use gpui::{
    App, AppContext as _, Bounds, TaskExt as _, TitlebarOptions, WindowBounds, WindowOptions, px,
    size,
};

#[cfg(feature = "backdrop-spike")]
use crate::backdrop_spike::PreviewRoot;
use crate::preview_shell::PreviewShell;

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let options = options::PreviewOptions::from_args();
    gpui_platform::application()
        .with_assets(kr_ui::KrAssets)
        .run(move |cx: &mut App| {
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let appearance = cx.window_appearance().into();
            kr_ui::init(appearance, cx);
            kr_ui::BundledFontLoader::init(font_search_roots(), cx);
            kr_platform_win::init_system_theme(cx);
            kr_platform_win::init_spell_checker(cx);
            kr_shell::init_drag_threshold(kr_platform_win::system_drag_threshold(), cx);
            kr_shell::init_library_calendar(Arc::new(kr_platform_win::WindowsLibraryCalendar), cx);
            kr_shell::init_popup_backdrop(
                Arc::new(|window, spec, cx| {
                    let surface = kr_platform_win::winappsdk::attach_popup_backdrop(
                        window,
                        popup_content_rect(spec.content_rect),
                        popup_backdrop_config(spec),
                        cx,
                    );
                    Box::new(PreviewPopupBackdrop(surface))
                }),
                cx,
            );

            let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
            let window_options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some(kr_i18n::t!("preview-window-title")),
                    ..Default::default()
                }),
                ..Default::default()
            };
            cx.open_window(window_options, move |window, cx| {
                let shell = cx.new(|cx| PreviewShell::new(options, window, cx));
                #[cfg(feature = "backdrop-spike")]
                {
                    cx.new(|cx| PreviewRoot::new(shell, window, cx))
                }
                #[cfg(not(feature = "backdrop-spike"))]
                {
                    shell
                }
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}

fn font_search_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        roots.push(dir.to_path_buf());
        roots.push(dir.join("assets"));
    }
    roots.push(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("assets"),
    );
    roots
}

struct PreviewPopupBackdrop(kr_platform_win::winappsdk::BackdropSurface);

impl kr_shell::PopupBackdropHandle for PreviewPopupBackdrop {
    fn attach_popup_exit(
        &self,
        hwnd: isize,
    ) -> gpui::Result<Option<Box<dyn gpui::PopupExitBackdrop>>> {
        self.0.attach_popup_exit(hwnd)
    }
    fn set_content_rect(&self, rect: kr_shell::PopupBackdropRectPx, scale_factor: f32) {
        self.0
            .set_content_rect(popup_content_rect(rect), scale_factor);
    }

    fn set_spec(&self, spec: kr_shell::PopupBackdropSpec, cx: &mut App) {
        self.0.set_config(popup_backdrop_config(spec), cx);
    }

    fn set_on_change(&self, callback: Box<dyn Fn(&mut App)>) {
        self.0.set_on_change(move |cx| callback(cx));
    }

    fn expects_backdrop(&self, cx: &App) -> bool {
        self.0.expects_backdrop(cx)
    }
}

const fn popup_content_rect(
    rect: kr_shell::PopupBackdropRectPx,
) -> kr_platform_win::winappsdk::PopupContentRect {
    kr_platform_win::winappsdk::PopupContentRect {
        x_px: rect.x_px,
        y_px: rect.y_px,
        width_px: rect.width_px,
        height_px: rect.height_px,
    }
}

const fn popup_backdrop_config(
    spec: kr_shell::PopupBackdropSpec,
) -> kr_platform_win::winappsdk::PopupBackdropConfig {
    use kr_core::model::appearance::MenuMaterialKind;
    use kr_platform_win::winappsdk::{BackdropMaterial, PopupBackdropConfig};

    // `menu_material.hpp:30-39` resolves `MenuMaterialKind::Default` from
    // `tokens.json` (`menu.material = "acrylic"`).
    let material = match spec.material {
        MenuMaterialKind::Default | MenuMaterialKind::Acrylic => BackdropMaterial::AcrylicBase,
        MenuMaterialKind::AcrylicThin => BackdropMaterial::AcrylicThin,
        MenuMaterialKind::Mica => BackdropMaterial::MicaBase,
        MenuMaterialKind::Solid => BackdropMaterial::Solid,
    };
    PopupBackdropConfig {
        material,
        frost: None,
        tint: None,
        // The preview has no page to refract.
        glass: None,
        corner_radius_dip: spec.corner_radius_dip,
        border_thickness_dip: spec.border_thickness_dip,
    }
}
