//! Windows App SDK NuGet fetch, `windows-bindgen` codegen, and runtime DLL staging.
//!
//! Pinned to the exact WinAppSDK 2.7.0 packages and SHA-256 digests used by KryptonUI
//! (`cmake/WindowsAppSDK.cmake`). Uses Windows' built-in `curl.exe` and `tar.exe`
//! so `xtask` needs no HTTP or archive crates.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Command;

use sha2::{Digest as _, Sha256};

use crate::{Error, Result, fail};

struct NugetPackage {
    id: &'static str,
    version: &'static str,
    sha256: &'static str,
}

const FOUNDATION: NugetPackage = NugetPackage {
    id: "microsoft.windowsappsdk.foundation",
    version: "2.7.0",
    sha256: "4131660bda7476eef751ce134c9847b5a79e4051809bffbf9dd171f4246afdf8",
};

const INTERACTIVE_EXPERIENCES: NugetPackage = NugetPackage {
    id: "microsoft.windowsappsdk.interactiveexperiences",
    version: "2.7.0",
    sha256: "5df51fd9e30a6093f737698ae8ad4e8d62d87f7081b00aa6a4ea0b893f03e1c2",
};

const WINUI: NugetPackage = NugetPackage {
    id: "microsoft.windowsappsdk.winui",
    version: "2.7.0",
    sha256: "027ecdc0c51a2d31fd25985616ef2e9438f02ee3e7b6e72fd0601ddb119688b4",
};

const PACKAGES: &[NugetPackage] = &[FOUNDATION, INTERACTIVE_EXPERIENCES, WINUI];

const BINDGEN_FILTERS: &[&str] = &[
    "Microsoft.UI.Composition.ICompositionSupportsSystemBackdrop",
    "Microsoft.UI.Composition.SystemBackdrops.DesktopAcrylicController::{CreateInstance, IsSupported, Kind, TintColor, TintOpacity, LuminosityOpacity, FallbackColor, ResetProperties, AddSystemBackdropTarget, RemoveAllSystemBackdropTargets, SetSystemBackdropConfiguration, State, StateChanged, Close}",
    "Microsoft.UI.Composition.SystemBackdrops.DesktopAcrylicKind",
    "Microsoft.UI.Composition.SystemBackdrops.MicaController::{CreateInstance, IsSupported, Kind, TintColor, TintOpacity, LuminosityOpacity, FallbackColor, ResetProperties, AddSystemBackdropTarget, RemoveAllSystemBackdropTargets, SetSystemBackdropConfiguration, State, StateChanged, Close}",
    "Microsoft.UI.Composition.SystemBackdrops.MicaKind",
    "Microsoft.UI.Composition.SystemBackdrops.SystemBackdropConfiguration::{CreateInstance, IsInputActive, IsHighContrast, HighContrastBackgroundColor, Theme}",
    "Microsoft.UI.Composition.SystemBackdrops.SystemBackdropState",
    "Microsoft.UI.Composition.SystemBackdrops.SystemBackdropTheme",
    "Microsoft.UI.Composition.SystemBackdrops.ISystemBackdropControllerWithTargets::{AddSystemBackdropTarget, RemoveAllSystemBackdropTargets, SetSystemBackdropConfiguration, State, StateChanged}",
    "Windows.Foundation.IClosable::{Close}",
    "Windows.UI.Color",
];

const XAML_BINDGEN_FILTERS: &[&str] = &[
    "Microsoft.UI.WindowId",
    "Microsoft.UI.Dispatching.DispatcherQueue::{GetForCurrentThread}",
    "Microsoft.UI.Dispatching.DispatcherQueueController::{CreateOnCurrentThread, ShutdownQueue}",
    "Microsoft.UI.Content.DesktopChildSiteBridge::{MoveAndResize, Show, Hide, WindowId}",
    "Microsoft.UI.Composition.ICompositionSupportsSystemBackdrop",
    "Microsoft.UI.Composition.SystemBackdrops.DesktopAcrylicController::{CreateInstance, IsSupported, Kind, TintColor, TintOpacity, LuminosityOpacity, FallbackColor, ResetProperties, AddSystemBackdropTarget, RemoveSystemBackdropTarget, RemoveAllSystemBackdropTargets, SetSystemBackdropConfiguration, Close}",
    "Microsoft.UI.Composition.SystemBackdrops.DesktopAcrylicKind",
    "Microsoft.UI.Composition.SystemBackdrops.MicaController::{CreateInstance, IsSupported, Kind, AddSystemBackdropTarget, RemoveSystemBackdropTarget, RemoveAllSystemBackdropTargets, SetSystemBackdropConfiguration, Close}",
    "Microsoft.UI.Composition.SystemBackdrops.MicaKind",
    "Microsoft.UI.Composition.SystemBackdrops.SystemBackdropConfiguration::{CreateInstance, IsInputActive, IsHighContrast, HighContrastBackgroundColor, Theme}",
    "Microsoft.UI.Composition.SystemBackdrops.SystemBackdropTheme",
    "Microsoft.UI.Composition.SystemBackdrops.ISystemBackdropControllerWithTargets::{AddSystemBackdropTarget, RemoveSystemBackdropTarget, RemoveAllSystemBackdropTargets, SetSystemBackdropConfiguration}",
    "Microsoft.UI.Xaml.Application::{CreateInstance, Resources}",
    "Microsoft.UI.Xaml.ResourceDictionary::{MergedDictionaries}",
    "Microsoft.UI.Xaml.Markup.IXamlMetadataProvider",
    "Microsoft.UI.Xaml.Markup.IXamlType::{}",
    "Microsoft.UI.Xaml.Markup.XmlnsDefinition",
    "Microsoft.UI.Xaml.Markup.XamlReader::{Load}",
    "Microsoft.UI.Xaml.XamlTypeInfo.XamlControlsXamlMetaDataProvider::{CreateInstance, GetXamlType, GetXmlnsDefinitions}",
    "Microsoft.UI.Xaml.Controls.XamlControlsResources::{CreateInstance}",
    "Microsoft.UI.Xaml.Hosting.WindowsXamlManager::{InitializeForCurrentThread, Close}",
    "Microsoft.UI.Xaml.Hosting.DesktopWindowXamlSource::{CreateInstance, Initialize, Content, SiteBridge, ShouldConstrainPopupsToWorkArea, Close}",
    "Microsoft.UI.Xaml.UIElement::{}",
    "Microsoft.UI.Xaml.FrameworkElement::{RequestedTheme, IsLoaded, Loaded, Margin, MinHeight}",
    "Microsoft.UI.Xaml.ElementTheme",
    "Microsoft.UI.Xaml.Thickness",
    "Microsoft.UI.Xaml.Style::{}",
    "Microsoft.UI.Xaml.RoutedEventArgs::{}",
    "Microsoft.UI.Xaml.RoutedEventHandler",
    "Microsoft.UI.Xaml.Controls.Control::{Padding, FontFamily, FontSize, Foreground}",
    "Microsoft.UI.Xaml.Controls.Grid::{CreateInstance}",
    "Microsoft.UI.Xaml.Media.Brush::{}",
    "Microsoft.UI.Xaml.Media.SolidColorBrush::{CreateInstanceWithColor}",
    "Microsoft.UI.Xaml.Media.FontFamily::{CreateInstanceWithName}",
    "Microsoft.UI.Xaml.Media.SystemBackdrop::{CreateInstance, GetDefaultSystemBackdropConfiguration, OnTargetConnected, OnTargetDisconnected, OnDefaultSystemBackdropConfigurationChanged}",
    "Microsoft.UI.Xaml.Controls.MenuFlyout::{CreateInstance, Items, MenuFlyoutPresenterStyle, ShowAt}",
    "Microsoft.UI.Xaml.Controls.Primitives.FlyoutBase::{AreOpenCloseAnimationsEnabled, ShouldConstrainToRootBounds, SystemBackdrop, Opened, Closed, Hide, ShowAt}",
    "Microsoft.UI.Xaml.Controls.Primitives.FlyoutShowOptions::{CreateInstance, Position}",
    "Microsoft.UI.Xaml.Controls.MenuFlyoutItemBase::{}",
    "Microsoft.UI.Xaml.Controls.MenuFlyoutItem::{CreateInstance, Text, Click, IsEnabled}",
    "Microsoft.UI.Xaml.Controls.ToggleMenuFlyoutItem::{CreateInstance, Text, IsChecked, Click}",
    "Microsoft.UI.Xaml.Controls.MenuFlyoutSeparator::{CreateInstance}",
    "Microsoft.UI.Xaml.XamlRoot::{}",
    "Windows.Foundation.IClosable::{Close}",
    "Windows.Foundation.Point",
    "Windows.Graphics.RectInt32",
    "Windows.UI.Color",
    "Windows.UI.Xaml.Interop.TypeName",
];

const TITLEBAR_BINDGEN_FILTERS: &[&str] = &[
    "Microsoft.UI.WindowId",
    "Microsoft.UI.Dispatching.DispatcherQueue::{GetForCurrentThread}",
    "Microsoft.UI.Dispatching.DispatcherQueueController::{CreateOnCurrentThread, ShutdownQueue}",
    "Microsoft.UI.Windowing.AppWindow::{GetFromWindowId, Id, TitleBar, ClientSize, Changed}",
    "Microsoft.UI.Windowing.AppWindowChangedEventArgs::{DidSizeChange, DidPresenterChange, DidVisibilityChange}",
    "Microsoft.UI.Windowing.AppWindowTitleBar::{IsCustomizationSupported, ExtendsContentIntoTitleBar, PreferredHeightOption, IconShowOptions, Height, LeftInset, RightInset, ButtonBackgroundColor, ButtonInactiveBackgroundColor, ButtonForegroundColor, ButtonInactiveForegroundColor, ButtonHoverBackgroundColor, ButtonHoverForegroundColor, ButtonPressedBackgroundColor, ButtonPressedForegroundColor}",
    "Microsoft.UI.Windowing.TitleBarHeightOption",
    "Microsoft.UI.Windowing.IconShowOptions",
    "Microsoft.UI.Input.InputNonClientPointerSource::{GetForWindowId, SetRegionRects, ClearRegionRects, GetRegionRects, PointerEntered, PointerExited, PointerMoved, PointerPressed, PointerReleased, EnteredMoveSize, ExitedMoveSize}",
    "Microsoft.UI.Input.NonClientRegionKind",
    "Microsoft.UI.Input.NonClientPointerEventArgs::{}",
    "Microsoft.UI.Input.EnteredMoveSizeEventArgs::{}",
    "Microsoft.UI.Input.ExitedMoveSizeEventArgs::{}",
    "Windows.Graphics.RectInt32",
    "Windows.Graphics.SizeInt32",
    "Windows.UI.Color",
];

pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    match args {
        ["fetch"] => fetch_all(root),
        ["bindgen"] => generate_bindings(root),
        ["titlebar-bindgen"] => generate_titlebar_bindings(root),
        ["stage"] => stage_bootstrap(root, false),
        ["stage", "--release"] => stage_bootstrap(root, true),
        _ => Err(Error::Usage),
    }
}

fn nuget_cache_dir(root: &Path) -> PathBuf {
    root.join("out").join("deps").join("nuget")
}

fn package_extract_dir(root: &Path, pkg: &NugetPackage) -> PathBuf {
    nuget_cache_dir(root).join(format!("{}.{}", pkg.id, pkg.version))
}

fn fetch_all(root: &Path) -> Result<()> {
    for pkg in PACKAGES {
        fetch_package(root, pkg)?;
    }
    Ok(())
}

fn fetch_package(root: &Path, pkg: &NugetPackage) -> Result<PathBuf> {
    let cache = nuget_cache_dir(root);
    fs::create_dir_all(&cache)?;

    let filename = format!("{}.{}.nupkg", pkg.id, pkg.version);
    let archive_path = cache.join(&filename);
    let extract_dir = package_extract_dir(root, pkg);
    let marker_path = extract_dir.join(".verified-sha256");

    let mut need_extract = !marker_path.exists()
        || fs::read_to_string(&marker_path)
            .map(|s| s.trim().to_owned())
            .ok()
            .as_deref()
            != Some(pkg.sha256);

    let archive_valid = archive_path.exists() && sha256_file(&archive_path)? == pkg.sha256;
    if archive_valid {
        println!("verified cached {filename}");
    } else {
        let url = format!(
            "https://api.nuget.org/v3-flatcontainer/{}/{}/{}",
            pkg.id, pkg.version, filename
        );
        let part_path = cache.join(format!("{filename}.part"));
        if part_path.exists() {
            fs::remove_file(&part_path)?;
        }

        println!("downloading {filename} ...");
        let status = Command::new("curl.exe")
            .args([
                "-fsSL",
                "--retry",
                "3",
                "-o",
                &part_path.display().to_string(),
                &url,
            ])
            .status()?;
        if !status.success() {
            drop(fs::remove_file(&part_path));
            return fail(format!("curl.exe failed downloading {url} (exit {status})"));
        }

        let actual = sha256_file(&part_path)?;
        if actual != pkg.sha256 {
            drop(fs::remove_file(&part_path));
            return fail(format!(
                "SHA-256 mismatch for {filename}: expected {}, got {actual}",
                pkg.sha256
            ));
        }

        if archive_path.exists() {
            fs::remove_file(&archive_path)?;
        }
        fs::rename(&part_path, &archive_path)?;
        need_extract = true;
    }

    if need_extract {
        if extract_dir.exists() {
            fs::remove_dir_all(&extract_dir)?;
        }
        fs::create_dir_all(&extract_dir)?;
        println!("extracting {filename} ...");
        let status = Command::new("tar.exe")
            .args([
                "-xf",
                &archive_path.display().to_string(),
                "-C",
                &extract_dir.display().to_string(),
            ])
            .status()?;
        if !status.success() {
            drop(fs::remove_dir_all(&extract_dir));
            return fail(format!(
                "tar.exe failed extracting {} (exit {status})",
                archive_path.display()
            ));
        }
        fs::write(&marker_path, format!("{}\n", pkg.sha256))?;
    }

    Ok(extract_dir)
}

fn generate_bindings(root: &Path) -> Result<()> {
    let ie_dir = fetch_package(root, &INTERACTIVE_EXPERIENCES)?;
    let winmd_dir = ie_dir.join("metadata").join("10.0.18362.0");
    if !winmd_dir.is_dir() {
        return fail(format!(
            "WinAppSDK metadata directory not found at {}",
            winmd_dir.display()
        ));
    }

    let output = root
        .join("crates")
        .join("kr_platform_win")
        .join("src")
        .join("winappsdk")
        .join("bindings.rs");
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }

    let tmp_dir = nuget_cache_dir(root);
    fs::create_dir_all(&tmp_dir)?;
    let tmp_output = tmp_dir.join("bindings.rs.tmp");
    let backup = tmp_dir.join("bindings.rs.bak");
    if tmp_output.exists() {
        fs::remove_file(&tmp_output)?;
    }

    println!("generating temporary {} ...", tmp_output.display());
    windows_bindgen::Bindgen::new()
        .input_default()
        .input(&winmd_dir)
        .full()
        .implement("Microsoft.UI.Composition.ICompositionSupportsSystemBackdrop")
        .filters(BINDGEN_FILTERS.iter().copied())
        .output(&tmp_output)
        .write();

    let raw_generated = fs::read_to_string(&tmp_output)?;
    let header = concat!(
        "// Generated by `cargo xtask winappsdk bindgen`. Do not hand-edit.\n",
        "#![allow(\n",
        "    clippy::allow_attributes,\n",
        "    clippy::all,\n",
        "    clippy::pedantic,\n",
        "    clippy::restriction,\n",
        "    clippy::nursery,\n",
        "    unsafe_code,\n",
        "    non_snake_case,\n",
        "    non_upper_case_globals,\n",
        "    non_camel_case_types,\n",
        "    dead_code,\n",
        "    missing_docs,\n",
        "    unused_imports,\n",
        "    unused_qualifications,\n",
        "    unused_lifetimes,\n",
        "    trivial_numeric_casts,\n",
        "    reason = \"generated by windows-bindgen via cargo xtask winappsdk bindgen\"\n",
        ")]\n\n",
        "use windows::Foundation as windows_reference;\n\n",
    );
    let new_contents = format!("{header}{raw_generated}").into_bytes();
    let had_old = output.exists();
    if had_old && fs::read(&output)? == new_contents {
        drop(fs::remove_file(&tmp_output));
        println!("WinAppSDK bindings are already up to date");
    } else {
        if had_old {
            fs::copy(&output, &backup)?;
        }
        fs::write(&output, &new_contents)?;

        println!("verifying `cargo check -p kr_platform_win` ...");
        let check_status = Command::new("cargo")
            .current_dir(root)
            .args(["check", "-p", "kr_platform_win"])
            .status()?;
        if !check_status.success() {
            if had_old {
                drop(fs::copy(&backup, &output));
            } else {
                drop(fs::remove_file(&output));
            }
            drop(fs::remove_file(&tmp_output));
            drop(fs::remove_file(&backup));
            return fail(
                "regenerated WinAppSDK bindings failed `cargo check -p kr_platform_win`; restored previous bindings.rs",
            );
        }

        drop(fs::remove_file(&tmp_output));
        drop(fs::remove_file(&backup));
        println!("wrote verified WinAppSDK bindings to {}", output.display());
    }

    generate_xaml_bindings(root, &winmd_dir)?;
    Ok(())
}

fn generate_titlebar_bindings(root: &Path) -> Result<()> {
    let ie_dir = fetch_package(root, &INTERACTIVE_EXPERIENCES)?;
    let winmd_dir = ie_dir.join("metadata").join("10.0.18362.0");
    if !winmd_dir.is_dir() {
        return fail(format!(
            "WinAppSDK metadata directory not found at {}",
            winmd_dir.display()
        ));
    }

    let output = root
        .join("crates")
        .join("kr_platform_win")
        .join("src")
        .join("winappsdk")
        .join("titlebar_bindings.rs");
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }

    let tmp_dir = nuget_cache_dir(root);
    fs::create_dir_all(&tmp_dir)?;
    let tmp_output = tmp_dir.join("titlebar_bindings.rs.tmp");
    if tmp_output.exists() {
        fs::remove_file(&tmp_output)?;
    }

    println!("generating temporary {} ...", tmp_output.display());
    windows_bindgen::Bindgen::new()
        .input_default()
        .input(&winmd_dir)
        .full()
        .filters(TITLEBAR_BINDGEN_FILTERS.iter().copied())
        .output(&tmp_output)
        .write();

    let raw_generated = fs::read_to_string(&tmp_output)?;
    let header = concat!(
        "// Generated by `cargo xtask winappsdk titlebar-bindgen`. Do not hand-edit.\n",
        "#![allow(\n",
        "    clippy::allow_attributes,\n",
        "    clippy::all,\n",
        "    clippy::pedantic,\n",
        "    clippy::restriction,\n",
        "    clippy::nursery,\n",
        "    unsafe_code,\n",
        "    non_snake_case,\n",
        "    non_upper_case_globals,\n",
        "    non_camel_case_types,\n",
        "    dead_code,\n",
        "    missing_docs,\n",
        "    unused_imports,\n",
        "    unused_qualifications,\n",
        "    unused_lifetimes,\n",
        "    trivial_numeric_casts,\n",
        "    reason = \"generated by windows-bindgen via cargo xtask winappsdk titlebar-bindgen\"\n",
        ")]\n\n",
        "use windows::Foundation as windows_reference;\n\n",
    );
    let new_contents = format!("{header}{raw_generated}").into_bytes();
    fs::write(&output, &new_contents)?;
    drop(fs::remove_file(&tmp_output));
    println!("wrote WinAppSDK titlebar bindings to {}", output.display());
    Ok(())
}

fn generate_xaml_bindings(root: &Path, ie_winmd_dir: &Path) -> Result<()> {
    let winui_dir = fetch_package(root, &WINUI)?;
    let winui_winmd_dir = winui_dir.join("metadata");
    if !winui_winmd_dir.is_dir() {
        return fail(format!(
            "WinAppSDK WinUI metadata directory not found at {}",
            winui_winmd_dir.display()
        ));
    }

    let output = root
        .join("crates")
        .join("kr_platform_win")
        .join("src")
        .join("winappsdk")
        .join("xaml_bindings.rs");
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent)?;
    }

    let tmp_dir = nuget_cache_dir(root);
    fs::create_dir_all(&tmp_dir)?;
    let tmp_output = tmp_dir.join("xaml_bindings.rs.tmp");
    let backup = tmp_dir.join("xaml_bindings.rs.bak");
    if tmp_output.exists() {
        fs::remove_file(&tmp_output)?;
    }

    println!("generating temporary {} ...", tmp_output.display());
    windows_bindgen::Bindgen::new()
        .input_default()
        .input(ie_winmd_dir)
        .input(&winui_winmd_dir)
        .compose("Microsoft.UI.Xaml.Application")
        .compose("Microsoft.UI.Xaml.Media.SystemBackdrop")
        .implement("Microsoft.UI.Xaml.Markup.IXamlMetadataProvider")
        .filters(XAML_BINDGEN_FILTERS.iter().copied())
        .output(&tmp_output)
        .write();

    let raw_generated = fs::read_to_string(&tmp_output)?;
    let header = concat!(
        "// Generated by `cargo xtask winappsdk bindgen` (spike-only WinUI XAML reference bindings). Do not hand-edit.\n",
        "#![allow(\n",
        "    clippy::allow_attributes,\n",
        "    clippy::all,\n",
        "    clippy::pedantic,\n",
        "    clippy::restriction,\n",
        "    clippy::nursery,\n",
        "    unsafe_code,\n",
        "    non_snake_case,\n",
        "    non_upper_case_globals,\n",
        "    non_camel_case_types,\n",
        "    dead_code,\n",
        "    missing_docs,\n",
        "    unused_imports,\n",
        "    unused_qualifications,\n",
        "    unused_lifetimes,\n",
        "    trivial_numeric_casts,\n",
        "    reason = \"generated by windows-bindgen via cargo xtask winappsdk bindgen\"\n",
        ")]\n\n",
        "use windows::Foundation as windows_reference;\n",
        "use windows::Foundation::Collections as windows_collections;\n\n",
    );
    let new_contents = format!("{header}{raw_generated}").into_bytes();
    let had_old = output.exists();
    if had_old && fs::read(&output)? == new_contents {
        drop(fs::remove_file(&tmp_output));
        println!("WinAppSDK XAML reference bindings are already up to date");
        return Ok(());
    }

    if had_old {
        fs::copy(&output, &backup)?;
    }
    fs::write(&output, &new_contents)?;

    println!("verifying `cargo check -p kr_platform_win --features backdrop-spike` ...");
    let check_status = Command::new("cargo")
        .current_dir(root)
        .args([
            "check",
            "-p",
            "kr_platform_win",
            "--features",
            "backdrop-spike",
        ])
        .status()?;
    if !check_status.success() {
        if had_old {
            drop(fs::copy(&backup, &output));
        } else {
            drop(fs::remove_file(&output));
        }
        drop(fs::remove_file(&tmp_output));
        drop(fs::remove_file(&backup));
        return fail(
            "regenerated WinAppSDK XAML bindings failed `cargo check -p kr_platform_win --features backdrop-spike`; restored previous xaml_bindings.rs",
        );
    }

    drop(fs::remove_file(&tmp_output));
    drop(fs::remove_file(&backup));
    println!(
        "wrote verified WinAppSDK XAML bindings to {}",
        output.display()
    );
    Ok(())
}

fn stage_bootstrap(root: &Path, release: bool) -> Result<()> {
    let foundation_dir = fetch_package(root, &FOUNDATION)?;
    let src_dll = foundation_dir
        .join("runtimes")
        .join("win-x64")
        .join("native")
        .join("Microsoft.WindowsAppRuntime.Bootstrap.dll");
    if !src_dll.is_file() {
        return fail(format!(
            "Bootstrap DLL not found inside verified package at {}",
            src_dll.display()
        ));
    }

    let profile = if release { "release" } else { "debug" };
    let target_dir = root.join("target").join(profile);
    fs::create_dir_all(&target_dir)?;
    let dst_dll = target_dir.join("Microsoft.WindowsAppRuntime.Bootstrap.dll");
    fs::copy(&src_dll, &dst_dll)?;
    println!("staged {}", dst_dll.display());
    Ok(())
}

fn sha256_file(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(buf.split_at(n).0);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(64);
    for byte in digest {
        write!(hex, "{byte:02x}").map_err(io::Error::other)?;
    }
    Ok(hex)
}
