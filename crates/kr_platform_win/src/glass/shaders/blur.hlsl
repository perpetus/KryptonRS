// Separable Gaussian blur of the page copy under a glass surface.
//
// Ported from SeparableGaussianBlur.hlsl of WinUI.Composition.Hlsl
// (MIT, Copyright (c) 2026 hoshiizumiya; see THIRD_PARTY_NOTICES.md).
//
// The kernel has a radius of 20 and a sigma of a third of that. Neighbouring
// taps are merged into ten bilinear pairs, so a pass reads 21 texels for any
// radius: the radius only spreads the samples.

Texture2D source : register(t0);
SamplerState linear_border : register(s0);

cbuffer BlurConstants : register(b0)
{
    // Origin and size of the output in the source's texture coordinates.
    float2 source_origin;
    float2 source_size;
    // One kernel step in texture coordinates, along the pass's axis.
    float2 kernel_step;
    float center_weight;
    float unused;
    // The part of the source that holds pixels of this surface.
    float2 source_minimum;
    float2 source_maximum;
    // Offset and weight of two pairs per row.
    float4 pairs[5];
};

struct Interpolated
{
    float4 position : SV_Position;
    float2 unit : TEXCOORD0;
};

// One triangle that covers the output.
Interpolated blur_vertex(uint id : SV_VertexID)
{
    Interpolated output;
    output.unit = float2((id << 1) & 2, id & 2);
    output.position = float4(output.unit * float2(2.0f, -2.0f) + float2(-1.0f, 1.0f), 0.0f, 1.0f);
    return output;
}

float4 sample_source(float2 uv)
{
    return source.SampleLevel(linear_border, clamp(uv, source_minimum, source_maximum), 0.0f);
}

float4 blur_fragment(Interpolated input) : SV_Target
{
    const float2 uv = source_origin + input.unit * source_size;
    float4 sum = sample_source(uv) * center_weight;
    [unroll]
    for (int row = 0; row < 5; ++row)
    {
        const float4 pair = pairs[row];
        const float2 near_offset = kernel_step * pair.x;
        const float2 far_offset = kernel_step * pair.z;
        sum += sample_source(uv + near_offset) * pair.y;
        sum += sample_source(uv - near_offset) * pair.y;
        sum += sample_source(uv + far_offset) * pair.w;
        sum += sample_source(uv - far_offset) * pair.w;
    }
    return sum;
}
