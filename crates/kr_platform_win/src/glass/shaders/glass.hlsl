// Liquid glass over the blurred page.
//
// Ported from LiquidGlass.hlsl of WinUI.Composition.Hlsl (MIT, Copyright (c)
// 2026 hoshiizumiya), whose lens and edge light follow the optical model
// published at kube.io. See THIRD_PARTY_NOTICES.md.
//
// Krypton's own parts are marked: the page copy carries pixels around the
// surface, so the lens may look past its edge; the surface keeps its light
// where the page has no pixels; and the page's brightness is held in the range
// that the text on the glass needs.

Texture2D backdrop : register(t0);
SamplerState linear_clamp : register(s0);

cbuffer GlassConstants : register(b0)
{
    // The surface in the output, in pixels.
    float2 surface_size;
    // Physical pixels per DIP.
    float scale;
    float corner_radius;

    // Texture coordinates of the surface's top left corner and of one pixel.
    float2 surface_origin;
    float2 texel;

    float refraction_strength;
    float refraction_normalization;
    float bezel_width;
    float glass_thickness;

    float refractive_index;
    float dispersion_strength;
    float dispersion_range;
    float shape_roundness;

    float highlight_strength;
    float highlight_sharpness;
    float specular_width;
    float specular_saturation;

    float light_angle;
    float border_thickness;
    float inner_shadow_strength;
    float saturation;

    float4 tint;

    // Krypton: how strongly bright (dark theme) or dark (light theme) parts of
    // the page are pulled towards the glass, and which of the two applies.
    float legibility;
    float keeps_dark;
    // The light that follows the pointer: its strength and its reach.
    float pointer_strength;
    float pointer_reach;

    float2 pointer;
    float2 unused;

    // The part of the backdrop texture that holds this surface's page.
    float2 page_minimum;
    float2 page_maximum;
};

struct Interpolated
{
    float4 position : SV_Position;
    float2 unit : TEXCOORD0;
};

float rounded_rect_distance(float2 p, float2 half_size, float radius)
{
    const float2 q = abs(p) - (half_size - radius.xx);
    return length(max(q, 0.0f.xx)) + min(max(q.x, q.y), 0.0f) - radius;
}

// The glass's height over the bezel: a convex squircle, (1 - (1 - t)^4)^(1/4).
float surface_height(float t)
{
    const float side = 1.0f - saturate(t);
    return pow(saturate(1.0f - side * side * side * side), 0.25f);
}

float surface_slope(float t)
{
    const float delta = 0.0001f;
    const float offset = t < 1.0f - delta ? delta : -delta;
    return (surface_height(t + offset) - surface_height(t)) / offset;
}

// How far a ray that falls straight onto the bezel leaves the glass from where
// it entered, by Snell's law.
float refraction_distance(float t, float bezel)
{
    const float height = surface_height(t);
    const float slope = surface_slope(t);
    const float inverse_length = rsqrt(max(slope * slope + 1.0f, 1e-6f));
    const float2 normal = float2(-slope * inverse_length, -inverse_length);
    const float eta = 1.0f / max(refractive_index, 1.0f);
    const float k = 1.0f - eta * eta * (1.0f - normal.y * normal.y);
    float result = 0.0f;
    if (k > 0.0f)
    {
        const float q = eta * normal.y + sqrt(k);
        const float2 refracted = float2(-q * normal.x, eta - q * normal.y);
        if (abs(refracted.y) > 1e-5f)
            result = refracted.x * ((height * bezel + glass_thickness) / refracted.y);
    }
    return result;
}

// The gradient of a superellipse, exact for roundness 2, 4 and 8 and blended
// between them, which saves a pow() per component.
float2 superellipse_gradient(float2 scaled)
{
    const float2 squared = scaled * scaled;
    const float2 gradient4 = scaled * squared;
    const float2 gradient8 = gradient4 * squared * squared;
    const float2 low = lerp(scaled, gradient4, saturate((shape_roundness - 2.0f) * 0.5f));
    const float2 high = lerp(gradient4, gradient8, saturate((shape_roundness - 4.0f) * 0.25f));
    return shape_roundness <= 4.0f ? low : high;
}

// The direction the bezel faces. Ordinary corners use a larger, rounder optical
// corner than the silhouette, so the lens bends through them; a pill keeps its
// true circle.
float2 bezel_normal(float2 local, float2 half_size, float radius, float optical_radius,
                    float medial_blend, bool rich_corners)
{
    const float2 signs = float2(local.x < 0.0f ? -1.0f : 1.0f, local.y < 0.0f ? -1.0f : 1.0f);
    const float active_radius = rich_corners ? optical_radius : radius;
    const float2 q = abs(local) - (half_size - active_radius.xx);
    const float2 outside = max(q, 0.0f.xx);
    float2 result = float2(0.0f, 1.0f);
    if (max(q.x, q.y) > 0.0f)
    {
        const float2 gradient =
            rich_corners ? superellipse_gradient(outside / max(active_radius, 1.0f)) : outside;
        const float gradient_length = length(gradient);
        if (gradient_length > 1e-6f)
            result = gradient / gradient_length;
        else if (q.x > q.y)
            result = float2(1.0f, 0.0f);
    }
    else if (rich_corners)
    {
        // Blend the 90 degree switch of the distance field's medial axis.
        const float t = smoothstep(-medial_blend, medial_blend, q.x - q.y);
        result = normalize(float2(t, 1.0f - t));
    }
    else if (q.x > q.y)
    {
        result = float2(1.0f, 0.0f);
    }
    return result * signs;
}

// 0 where a corner meets a straight edge, 1 around its middle.
float corner_weight(float2 local, float2 half_size, float radius)
{
    const float2 corner = max(abs(local) - (half_size - radius.xx), 0.0f.xx);
    const float t = saturate(2.0f * min(corner.x, corner.y) / max(radius, 1.0f));
    return t * t * (3.0f - 2.0f * t);
}

float3 with_saturation(float3 color, float amount)
{
    const float luminance = dot(color, float3(0.2126f, 0.7152f, 0.0722f));
    return lerp(luminance.xxx, color, max(amount, 0.0f));
}

// Krypton: rolls off the end of the page's range that the text on the glass
// shares, and leaves the rest as clear as it is.
float3 with_legibility(float3 color)
{
    const float luminance = dot(color, float3(0.2126f, 0.7152f, 0.0722f));
    const float3 darker = color / (1.0f + legibility * luminance);
    const float3 lighter = 1.0f - (1.0f - color) / (1.0f + legibility * (1.0f - luminance));
    return lerp(lighter, darker, keeps_dark);
}

float4 sample_page(float2 uv)
{
    return backdrop.SampleLevel(linear_clamp, clamp(uv, page_minimum, page_maximum), 0.0f);
}

// The straight colour of a premultiplied sample.
float3 straight(float4 value, float3 fallback)
{
    return value.a > 1e-4f ? value.rgb / value.a : fallback;
}

float edge_profile(float depth, float width, float feather)
{
    const float normalized = max(depth, 0.0f) / width;
    const float arc = sqrt(saturate(1.0f - (1.0f - normalized) * (1.0f - normalized)));
    const float support =
        1.0f - smoothstep(2.0f, 2.0f + max(feather / width, 0.25f), normalized);
    return saturate(arc * support);
}

float smoother_step(float t)
{
    t = saturate(t);
    return t * t * t * (t * (t * 6.0f - 15.0f) + 10.0f);
}

float4 glass_fragment(Interpolated input) : SV_Target
{
    const float2 position = input.position.xy;
    const float2 half_size = surface_size * 0.5f;
    const float2 local = position - half_size;
    const float half_minimum = max(min(half_size.x, half_size.y), 1.0f);
    const float radius = clamp(corner_radius, 0.0f, half_minimum);
    const float edge = rounded_rect_distance(local, half_size, radius);

    // The silhouette is fully covered up to its edge and fades outside it.
    const float feather = max(scale, 0.5f);
    const float coverage = 1.0f - smoothstep(0.0f, feather, edge);
    [branch]
    if (coverage <= 0.0f)
        return 0.0f.xxxx;

    const float depth = max(-edge, 0.0f);
    const float2 page_uv = surface_origin + position * texel;
    const float bezel = clamp(bezel_width, 1.0f, max(half_minimum - 0.5f, 1.0f));

    const bool distinct_corners = radius > 0.5f && radius < half_minimum - 0.5f;
    const float corner = distinct_corners ? corner_weight(local, half_size, radius) : 0.0f;
    const float optical_radius =
        distinct_corners ? min(max(radius, bezel * 1.25f), half_minimum) : radius;
    const float medial_blend = distinct_corners ? clamp(bezel * 0.12f, 1.0f, 4.0f) : 0.5f;
    const float2 normal =
        bezel_normal(local, half_size, radius, optical_radius, medial_blend, distinct_corners);

    const float4 center = sample_page(page_uv);
    const float3 center_color = straight(center, 0.0f.xxx);
    float3 color = center_color;
    // Krypton: how much of the page lies here, so what is underneath the glass
    // shows where the page has no pixels.
    float presence = center.a;

    [branch]
    if (depth < bezel)
    {
        const float t = depth / bezel;
        const float gain = refraction_strength / 24.0f * refraction_normalization *
            (1.0f + 0.28f * corner);
        const float limit = max(max(surface_size.x, surface_size.y) * 0.48f, 1.0f);
        const float displacement = clamp(refraction_distance(t, bezel) * gain, -limit, limit);
        const float2 bent = page_uv - normal * displacement * texel;

        // The rim compresses many texels into one, so integrate them along the
        // edge's normal instead of taking a single noisy sample.
        const float next = clamp(
            refraction_distance(saturate((depth + 1.0f) / bezel), bezel) * gain, -limit, limit);
        const float2 spread = normal * texel * min(abs(next - displacement), 8.0f * scale);
        float4 footprint = 0.0f.xxxx;
        [unroll]
        for (int tap = 0; tap < 8; ++tap)
            footprint += sample_page(bent + spread * (float(tap) / 7.0f - 0.5f));
        footprint *= 0.125f;
        presence = footprint.a;
        const float3 green = straight(footprint, center_color);

        const float fringe = 1.0f - smoothstep(0.18f * dispersion_range, dispersion_range, t);
        const float split = min(dispersion_strength * fringe *
            (0.35f * scale + min(abs(displacement) * 0.04f, 1.5f * scale)) *
            (1.0f + 0.85f * corner), 8.0f * scale);
        const float2 fan = normal * texel * split;
        const float3 red = straight(sample_page(bent - fan), green);
        const float3 orange = straight(sample_page(bent - fan * (2.0f / 3.0f)), green);
        const float3 yellow = straight(sample_page(bent - fan * (1.0f / 3.0f)), green);
        const float3 cyan = straight(sample_page(bent + fan * (1.0f / 3.0f)), green);
        const float3 blue = straight(sample_page(bent + fan * (2.0f / 3.0f)), green);
        const float3 purple = straight(sample_page(bent + fan), green);
        color = float3(
            (red.r + orange.r + yellow.r) / 3.5f + purple.r / 7.0f,
            orange.g / 7.0f + (yellow.g + green.g + cyan.g) / 3.5f,
            (green.b + cyan.b + blue.b + purple.b) * 0.25f);
    }

    color = with_saturation(color, saturation);
    color = with_legibility(saturate(color));
    color = lerp(color, tint.rgb, tint.a);

    const float shade = 1.0f - smoothstep(0.0f, max(bezel * 0.65f, 1.0f), depth);
    color *= 1.0f - shade * inner_shadow_strength;

    // The light on the edge. Its colour is taken from the page while there is
    // one, and the light itself lies over the glass and what is beneath it.
    const float width = max(specular_width, 0.25f) * scale;
    const float profile = edge_profile(depth, width, feather);
    const float2 light = float2(cos(light_angle), sin(light_angle));
    const float specular = saturate(profile *
        pow(saturate(abs(dot(normal, light))), max(highlight_sharpness, 0.25f)) *
        (1.0f + 0.18f * corner));
    const float specular_mask = specular * specular;
    color = lerp(color, with_saturation(color, specular_saturation), specular_mask);
    color = saturate(color);

    float4 result = float4(color * presence, presence);
    const float border = border_thickness > 1e-4f
        ? 1.0f - smoothstep(border_thickness, border_thickness + feather, depth)
        : 0.0f;
    const float border_alpha = border * 0.20f * highlight_strength;
    result = lerp(result, float4(1.0f, 1.0f, 1.0f, 1.0f), border_alpha);
    result = lerp(result, float4(specular.xxx, 1.0f), saturate(specular_mask * highlight_strength));

    [branch]
    if (pointer_strength > 0.0f && pointer_reach > 0.0f && profile > 0.0f)
    {
        const float2 to_pointer = pointer - position;
        const float reach = length(to_pointer);
        const float2 direction = to_pointer / max(reach, 1e-4f);
        const float field = smoother_step(1.0f - smoothstep(0.0f, pointer_reach, reach));
        const float facing = saturate(-dot(normal, direction));
        const float angular = pow(saturate(0.15f + 0.85f * facing),
                                  max(highlight_sharpness * 0.85f, 0.5f));
        const float glow = saturate(profile * angular * lerp(field, sqrt(field), 0.28f)) *
            pointer_strength;
        result = lerp(result, 1.0f.xxxx, saturate(glow));
    }
    return result * coverage;
}
