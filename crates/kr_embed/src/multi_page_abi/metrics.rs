//! Host metrics, with each extension written only when the prefix covers it.

use std::{
    ffi::c_void,
    mem::{offset_of, size_of},
};

use kr_abi_types::{
    KrMultiPageMetrics, KrResult, KrResult_KR_ERR_INVALID_ARGUMENT, KrResult_KR_OK,
};
use kr_core::metrics::multi_page::{
    GLANCE_INSET, GLANCE_LAYOUT, GLANCE_TOOLBAR_HEIGHT, HOST_LAYOUT,
};

use crate::spike::with_result;

use super::output::{Output, put};

pub(super) unsafe extern "C" fn get(
    handle: *mut c_void,
    output: *mut KrMultiPageMetrics,
) -> KrResult {
    with_result(handle, |shell| {
        let controls_on_left = shell.snapshot().glance_controls_on_left();
        // SAFETY: The host owns a writable size-prefixed record for the call.
        let Some(output) = (unsafe {
            Output::new(
                output,
                offset_of!(KrMultiPageMetrics, motion_ms) + size_of::<u32>(),
            )
        }) else {
            return KrResult_KR_ERR_INVALID_ARGUMENT;
        };
        put!(
            output,
            KrMultiPageMetrics,
            divider_width,
            HOST_LAYOUT.divider_width
        );
        put!(output, KrMultiPageMetrics, glance_inset, GLANCE_INSET);
        put!(
            output,
            KrMultiPageMetrics,
            glance_toolbar_height,
            GLANCE_TOOLBAR_HEIGHT
        );
        put!(output, KrMultiPageMetrics, motion_ms, HOST_LAYOUT.motion_ms);
        put!(
            output,
            KrMultiPageMetrics,
            outline_width,
            HOST_LAYOUT.outline_width
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_button_size,
            GLANCE_LAYOUT.button_size
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_button_gap,
            GLANCE_LAYOUT.button_gap
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_controls_padding,
            GLANCE_LAYOUT.controls_padding
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_icon_size,
            HOST_LAYOUT.glance_icon_size
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_motion_ms,
            HOST_LAYOUT.glance_motion_ms
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_controls_ms,
            HOST_LAYOUT.glance_controls_ms
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_controls_offset,
            HOST_LAYOUT.glance_controls_offset
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_parent_scale,
            HOST_LAYOUT.glance_parent_scale
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_parent_opacity,
            HOST_LAYOUT.glance_parent_opacity
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_shadow_blur,
            HOST_LAYOUT.glance_shadow_blur
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_shadow_offset,
            HOST_LAYOUT.glance_shadow_offset
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_button_shadow_blur,
            HOST_LAYOUT.glance_button_shadow_blur
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_hover_scale,
            HOST_LAYOUT.glance_hover_scale
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_press_scale,
            HOST_LAYOUT.glance_press_scale
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_disabled_opacity,
            HOST_LAYOUT.glance_disabled_opacity
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_controls_on_left,
            controls_on_left
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_button_motion_ms,
            HOST_LAYOUT.glance_button_motion_ms
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_close_speed,
            HOST_LAYOUT.glance_close_speed
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_genie_source_scale_x,
            HOST_LAYOUT.glance_genie_source_scale_x
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_genie_source_scale_y,
            HOST_LAYOUT.glance_genie_source_scale_y
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_genie_neck_scale_x,
            HOST_LAYOUT.glance_genie_neck_scale_x
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_genie_neck_scale_y,
            HOST_LAYOUT.glance_genie_neck_scale_y
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_genie_bend_degrees,
            HOST_LAYOUT.glance_genie_bend_degrees
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_genie_travel,
            HOST_LAYOUT.glance_genie_travel
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_genie_first_fraction,
            HOST_LAYOUT.glance_genie_first_fraction
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_genie_second_fraction,
            HOST_LAYOUT.glance_genie_second_fraction
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_genie_settle_scale,
            HOST_LAYOUT.glance_genie_settle_scale
        );
        put!(
            output,
            KrMultiPageMetrics,
            glance_genie_source_opacity,
            HOST_LAYOUT.glance_genie_source_opacity
        );
        KrResult_KR_OK
    })
}
