//! The two objects Composition takes from Direct2D: a Gaussian blur
//! description (`native_gaussian_blur.hpp`) and the band's bell path.

#![expect(
    clippy::inline_always,
    reason = "windows_core::implement generates #[inline(always)] bridge methods"
)]

use std::sync::{Mutex, PoisonError};

use kr_ui::{tokens::voice_glow::band, voice_glow::voice_bell};
use windows::{
    Foundation::{IPropertyValue, Numerics::Vector2, PropertyValue},
    Graphics::{
        Effects::{
            IGraphicsEffect, IGraphicsEffect_Impl, IGraphicsEffectSource,
            IGraphicsEffectSource_Impl,
        },
        IGeometrySource2D, IGeometrySource2D_Impl,
    },
    UI::Composition::{CompositionEffectSourceParameter, CompositionPath},
    Win32::{
        Foundation::{E_INVALIDARG, E_NOTIMPL, E_POINTER},
        Graphics::Direct2D::{
            CLSID_D2D1GaussianBlur,
            Common::{D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN},
            D2D1_FACTORY_TYPE_MULTI_THREADED, D2D1CreateFactory, ID2D1Factory, ID2D1Geometry,
        },
        System::WinRT::Graphics::Direct2D::{
            GRAPHICS_EFFECT_PROPERTY_MAPPING, GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT,
            IGeometrySource2DInterop, IGeometrySource2DInterop_Impl, IGraphicsEffectD2D1Interop,
            IGraphicsEffectD2D1Interop_Impl,
        },
    },
    core::{Error, GUID, HSTRING, Interface as _, PCWSTR, Ref, Result, implement},
};

/// Direct2D's property order: standard deviation, optimization, border mode.
const PROPERTIES: [&str; 3] = ["BlurAmount", "Optimization", "BorderMode"];
const OPTIMIZATION_BALANCED: u32 = 1;
const BORDER_MODE_SOFT: u32 = 0;

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct GaussianBlur {
    name: Mutex<HSTRING>,
    source: CompositionEffectSourceParameter,
}

/// Describes a blur of `source`. Its standard deviation is the only property
/// that animates, as `<name>.BlurAmount`.
pub(super) fn gaussian_blur(
    name: &HSTRING,
    source: CompositionEffectSourceParameter,
) -> IGraphicsEffect {
    GaussianBlur {
        name: Mutex::new(name.clone()),
        source,
    }
    .into()
}

impl IGraphicsEffectSource_Impl for GaussianBlur_Impl {}

impl IGraphicsEffect_Impl for GaussianBlur_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(self
            .name
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone())
    }

    fn SetName(&self, name: &HSTRING) -> Result<()> {
        name.clone_into(&mut self.name.lock().unwrap_or_else(PoisonError::into_inner));
        Ok(())
    }
}

impl IGraphicsEffectD2D1Interop_Impl for GaussianBlur_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(CLSID_D2D1GaussianBlur)
    }

    fn GetNamedPropertyMapping(
        &self,
        name: &PCWSTR,
        index: *mut u32,
        mapping: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        if name.is_null() || index.is_null() || mapping.is_null() {
            return Err(Error::from_hresult(E_POINTER));
        }
        // SAFETY: Composition passes a terminated property name.
        let name = unsafe { name.to_string() }?;
        let position = PROPERTIES
            .iter()
            .position(|known| *known == name)
            .and_then(|position| u32::try_from(position).ok())
            .ok_or_else(|| Error::from_hresult(E_INVALIDARG))?;
        // SAFETY: Composition passes a writable result, checked above.
        unsafe { index.write(position) };
        // SAFETY: As above.
        unsafe { mapping.write(GRAPHICS_EFFECT_PROPERTY_MAPPING_DIRECT) };
        Ok(())
    }

    fn GetPropertyCount(&self) -> Result<u32> {
        u32::try_from(PROPERTIES.len()).map_err(|_| Error::from_hresult(E_INVALIDARG))
    }

    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        let value = match index {
            // The brush animates the deviation. This is its first value.
            0 => PropertyValue::CreateSingle(0.0),
            1 => PropertyValue::CreateUInt32(OPTIMIZATION_BALANCED),
            2 => PropertyValue::CreateUInt32(BORDER_MODE_SOFT),
            _ => return Err(Error::from_hresult(E_INVALIDARG)),
        }?;
        value.cast()
    }

    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        if index == 0 {
            self.source.cast()
        } else {
            Err(Error::from_hresult(E_INVALIDARG))
        }
    }

    fn GetSourceCount(&self) -> Result<u32> {
        Ok(1)
    }
}

/// Hands a Direct2D geometry to `CompositionPath`.
#[implement(IGeometrySource2D, IGeometrySource2DInterop)]
struct GeometrySource {
    geometry: SharedGeometry,
}

/// A closed geometry of a multithreaded factory.
struct SharedGeometry(ID2D1Geometry);

// SAFETY: The path is immutable once closed, and its factory serialises calls.
unsafe impl Send for SharedGeometry {}
// SAFETY: As above.
unsafe impl Sync for SharedGeometry {}

impl IGeometrySource2D_Impl for GeometrySource_Impl {}

impl IGeometrySource2DInterop_Impl for GeometrySource_Impl {
    fn GetGeometry(&self) -> Result<ID2D1Geometry> {
        Ok(self.geometry.0.clone())
    }

    fn TryGetGeometryUsingFactory(&self, _factory: Ref<ID2D1Factory>) -> Result<ID2D1Geometry> {
        Err(Error::from_hresult(E_NOTIMPL))
    }
}

/// The bell over `[-1, 1]` at heights in `[0, 1]`. Shapes scale it to the bar.
pub(super) fn bell_path() -> Result<CompositionPath> {
    // SAFETY: Direct2D takes no options here and returns an owned factory.
    let factory: ID2D1Factory =
        unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None) }?;
    // SAFETY: Creates an empty path on the live factory.
    let path = unsafe { factory.CreatePathGeometry() }?;
    // SAFETY: A new path opens once.
    let sink = unsafe { path.Open() }?;
    let point = |t: f32| Vector2::new(t, voice_bell(t));
    let line: Vec<Vector2> = (1..=band::SAMPLES)
        .map(|sample| point(2.0 * f32::from(sample) / f32::from(band::SAMPLES) - 1.0))
        .collect();
    // SAFETY: The sink is open, with no figure begun.
    unsafe { sink.BeginFigure(point(-1.0), D2D1_FIGURE_BEGIN_HOLLOW) };
    // SAFETY: The figure is open, and the sink copies the points.
    unsafe { sink.AddLines(&line) };
    // SAFETY: Ends the figure begun above.
    unsafe { sink.EndFigure(D2D1_FIGURE_END_OPEN) };
    // SAFETY: Every figure has ended.
    unsafe { sink.Close() }?;
    let source: IGeometrySource2D = GeometrySource {
        geometry: SharedGeometry(path.cast()?),
    }
    .into();
    CompositionPath::Create(&source)
}
