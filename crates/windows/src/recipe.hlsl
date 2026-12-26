Texture2D<float4> grabbed : register(t0);
SamplerState between : register(s0);
cbuffer Shape : register(b0) { float2 size; float4 reach; };

float4 Cover(uint n : SV_VertexID) : SV_Position
{
    return float4(n == 1 ? 3 : -1, n == 2 ? -3 : 1, 0, 1);
}

float3 Color(float2 at, float2 r)
{
    at /= size;
    return (grabbed.SampleLevel(between, at + r, 0).rgb
        + grabbed.SampleLevel(between, at - r, 0).rgb
        + grabbed.SampleLevel(between, at + float2(r.x, -r.y), 0).rgb
        + grabbed.SampleLevel(between, at + float2(-r.x, r.y), 0).rgb) / 4;
}

// The brightness of every pixel, and below it the two colors of every fourth, side by side. That's NV12.
float Planes(float4 at : SV_Position) : SV_Target
{
    if (at.y < size.y) return dot(Color(at.xy, reach.xy), float3(0.18259, 0.61423, 0.06201)) + 16 / 255.0;
    float3 c = Color(floor(float2(at.x / 2, at.y - size.y)) * 2 + 1, reach.zw);
    float3 share = frac(at.x / 2) < 0.5 ? float3(-0.10064, -0.33857, 0.43922) : float3(0.43922, -0.39894, -0.04027);
    return dot(c, share) + 128 / 255.0;
}
