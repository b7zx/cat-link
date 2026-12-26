//! Shrinks captured pictures and turns them into NV12, on the graphics card if it can.

use std::{mem, ptr, slice};
use windows::{
    Win32::{
        Foundation::{E_FAIL, HMODULE},
        Graphics::{
            Direct3D::{
                D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, Fxc::D3DCompile,
                ID3DBlob,
            },
            Direct3D11::*,
            Dxgi::{
                Common::{DXGI_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R8_UNORM, DXGI_SAMPLE_DESC},
                IDXGIDevice,
            },
        },
    },
    core::{Error, Interface, PCSTR, Result, s},
};

const RECIPE: &str = include_str!("recipe.hlsl");

/// The size to send, no larger than `lines` high in 16:9 and always even.
pub(crate) fn fit(width: u32, height: u32, lines: u32) -> (u32, u32) {
    let (w, h, l) = (f64::from(width), f64::from(height), f64::from(lines));
    let k = ((l * 16.0 / 9.0).round() / w).min(l / h).min(1.0);
    let even = |v: f64| ((v * k).round() as u32 & !1).max(16);
    (even(w), even(h))
}

fn light(p: &[u8]) -> u8 {
    ((47 * u32::from(p[2]) + 157 * u32::from(p[1]) + 16 * u32::from(p[0]) + 4224) >> 8) as u8
}

/// The same as the recipe for the graphics card, only without smoothing.
fn convert(from: &[u8], row: usize, source: (u32, u32), size: (u32, u32), to: &mut [u8]) {
    let (w, h) = (size.0 as usize, size.1 as usize);
    let pick = |n: usize, of: usize, from: u32| (((n as f64 + 0.5) * f64::from(from) / of as f64) as usize).min(from as usize - 1);
    let columns: Vec<usize> = (0..w).map(|x| pick(x, w, source.0) * 4).collect();
    let (lights, colors) = to.split_at_mut(w * h);
    for y in 0..h {
        let line = &from[pick(y, h, source.1) * row..];
        for (to, x) in lights[y * w..][..w].iter_mut().zip(&columns) {
            *to = light(&line[*x..]);
        }
        if y % 2 == 0 {
            for (to, x) in colors[y / 2 * w..][..w].chunks_mut(2).zip(columns.iter().step_by(2)) {
                let [b, g, r] = [0, 1, 2].map(|i| i32::from(line[x + i]));
                to[0] = ((-26 * r - 87 * g + 112 * b + 32896) >> 8) as u8;
                to[1] = ((112 * r - 102 * g - 10 * b + 32896) >> 8) as u8;
            }
        }
    }
}

/// What the graphics card needs for one size of picture.
struct Card {
    shape: ID3D11Buffer,
    picture: ID3D11ShaderResourceView,
    flat: ID3D11Texture2D,
    target: ID3D11RenderTargetView,
    cover: ID3D11VertexShader,
    planes: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
}

struct Shape {
    source: (u32, u32),
    size: (u32, u32),
    last: ID3D11Texture2D,
    readable: ID3D11Texture2D,
    card: std::result::Result<Card, String>,
}

pub(crate) struct Graphics {
    pub device: ID3D11Device,
    context: ID3D11DeviceContext,
    shape: Option<Shape>,
}

/// For calls that say they worked but may still hand over nothing.
fn need<T>(made: Option<T>) -> Result<T> {
    made.ok_or_else(|| Error::from_hresult(E_FAIL))
}

pub(crate) fn describe(texture: &ID3D11Texture2D) -> D3D11_TEXTURE2D_DESC {
    let mut shape = D3D11_TEXTURE2D_DESC::default();
    // SAFETY: only a question.
    unsafe { texture.GetDesc(&mut shape) };
    shape
}

// SAFETY, for all calls below: they get valid objects of the same device, and pointers to values that outlive the call.
impl Graphics {
    pub fn new() -> Result<Self> {
        Self::with(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| Self::with(D3D_DRIVER_TYPE_WARP))
    }

    fn with(kind: D3D_DRIVER_TYPE) -> Result<Self> {
        let (mut device, mut context) = (None, None);
        unsafe {
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
            D3D11CreateDevice(None, kind, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))?;
        }
        let (device, context) = (need(device)?, need(context)?);
        // Windows uses the device from its own threads too.
        if let Ok(guard) = context.cast::<ID3D11Multithread>() {
            let _ = unsafe { guard.SetMultithreadProtected(true) };
        }
        if let Ok(queue) = device.cast::<IDXGIDevice>() {
            // Before the game's own work, or a busy game would make the picture stutter.
            let _ = unsafe { queue.SetGPUThreadPriority(7) };
        }
        Ok(Self { device, context, shape: None })
    }

    pub fn about(&self) -> &str {
        match self.shape.as_ref().map(|s| &s.card) {
            Some(Err(why)) => why,
            _ => "graphics card",
        }
    }

    pub fn source(&self) -> (u32, u32) {
        self.shape.as_ref().map_or((0, 0), |s| s.source)
    }

    pub fn size(&self) -> (u32, u32) {
        self.shape.as_ref().map_or((0, 0), |s| s.size)
    }

    fn texture(&self, (width, height): (u32, u32), format: DXGI_FORMAT, bind: D3D11_BIND_FLAG) -> Result<ID3D11Texture2D> {
        let readable = bind.0 == 0;
        let shape = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: if readable { D3D11_USAGE_STAGING } else { D3D11_USAGE_DEFAULT },
            BindFlags: bind.0 as u32,
            CPUAccessFlags: if readable { D3D11_CPU_ACCESS_READ.0 as u32 } else { 0 },
            MiscFlags: 0,
        };
        let mut made = None;
        unsafe { self.device.CreateTexture2D(&shape, None, Some(&mut made))? };
        need(made)
    }

    /// Gets ready for pictures of this size.
    pub fn shape(&mut self, source: (u32, u32), lines: u32) -> Result<()> {
        self.shape = None;
        let size = fit(source.0, source.1, lines);
        let last = self.texture(source, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_SHADER_RESOURCE)?;
        let card = self.card(source, size, &last).map_err(|e| format!("processor, {e}"));
        let readable = match &card {
            Ok(_) => self.texture((size.0, size.1 * 3 / 2), DXGI_FORMAT_R8_UNORM, D3D11_BIND_FLAG(0))?,
            Err(_) => self.texture(source, DXGI_FORMAT_B8G8R8A8_UNORM, D3D11_BIND_FLAG(0))?,
        };
        self.shape = Some(Shape { source, size, last, readable, card });
        Ok(())
    }

    fn card(&self, source: (u32, u32), size: (u32, u32), last: &ID3D11Texture2D) -> Result<Card> {
        let (sw, sh, w, h) = (source.0 as f32, source.1 as f32, size.0 as f32, size.1 as f32);
        let (x, y) = (sw / w, sh / h);
        let numbers = [w, h, 0.0, 0.0, (x - 1.0) / 4.0 / sw, (y - 1.0) / 4.0 / sh, (2.0 * x - 1.0) / 4.0 / sw, (2.0 * y - 1.0) / 4.0 / sh];
        let about = D3D11_BUFFER_DESC { ByteWidth: 32, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
        let first = D3D11_SUBRESOURCE_DATA { pSysMem: numbers.as_ptr().cast(), ..Default::default() };
        let flat = self.texture((size.0, size.1 * 3 / 2), DXGI_FORMAT_R8_UNORM, D3D11_BIND_RENDER_TARGET)?;
        let how = D3D11_SAMPLER_DESC {
            Filter: D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT,
            AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
            AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
            MaxAnisotropy: 1,
            ComparisonFunc: D3D11_COMPARISON_NEVER,
            MaxLOD: f32::MAX,
            ..Default::default()
        };
        let (mut shape, mut picture, mut target, mut cover, mut planes, mut sampler) = (None, None, None, None, None, None);
        unsafe {
            self.device.CreateBuffer(&about, Some(&first), Some(&mut shape))?;
            self.device.CreateShaderResourceView(last, None, Some(&mut picture))?;
            self.device.CreateRenderTargetView(&flat, None, Some(&mut target))?;
            self.device.CreateVertexShader(&compile(s!("Cover"), s!("vs_4_0"))?, None, Some(&mut cover))?;
            self.device.CreatePixelShader(&compile(s!("Planes"), s!("ps_4_0"))?, None, Some(&mut planes))?;
            self.device.CreateSamplerState(&how, Some(&mut sampler))?;
        }
        Ok(Card {
            shape: need(shape)?,
            picture: need(picture)?,
            flat,
            target: need(target)?,
            cover: need(cover)?,
            planes: need(planes)?,
            sampler: need(sampler)?,
        })
    }

    /// Keeps a copy, as Windows wants its picture back.
    pub fn take(&self, texture: &ID3D11Texture2D) {
        if let Some(s) = &self.shape {
            unsafe { self.context.CopyResource(&s.last, texture) };
        }
    }

    /// The last picture in NV12.
    pub fn write(&self, to: &mut Vec<u8>) -> Result<()> {
        let s = need(self.shape.as_ref())?;
        let (w, h) = (s.size.0 as usize, s.size.1 as usize);
        to.resize(w * h * 3 / 2, 0);
        unsafe {
            match &s.card {
                Ok(card) => {
                    self.paint(card, s.size);
                    self.context.CopyResource(&s.readable, &card.flat);
                }
                Err(_) => self.context.CopyResource(&s.readable, &s.last),
            }
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            self.context.Map(&s.readable, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;
            let row = mapped.RowPitch as usize;
            if s.card.is_ok() {
                for (y, line) in to.chunks_exact_mut(w).enumerate() {
                    ptr::copy_nonoverlapping(mapped.pData.cast::<u8>().add(y * row), line.as_mut_ptr(), w);
                }
            } else {
                // The last row may end before its pitch does.
                let bytes = (s.source.1 as usize - 1) * row + s.source.0 as usize * 4;
                convert(slice::from_raw_parts(mapped.pData.cast(), bytes), row, s.source, s.size, to);
            }
            self.context.Unmap(&s.readable, 0);
        }
        Ok(())
    }

    unsafe fn paint(&self, card: &Card, size: (u32, u32)) {
        let c = &self.context;
        let view = D3D11_VIEWPORT { Width: size.0 as f32, Height: (size.1 * 3 / 2) as f32, MaxDepth: 1.0, ..Default::default() };
        unsafe {
            c.IASetInputLayout(None);
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&card.cover, None);
            c.PSSetShader(&card.planes, None);
            c.PSSetConstantBuffers(0, Some(&[Some(card.shape.clone())]));
            c.PSSetShaderResources(0, Some(&[Some(card.picture.clone())]));
            c.PSSetSamplers(0, Some(&[Some(card.sampler.clone())]));
            c.RSSetState(None);
            c.RSSetViewports(Some(&[view]));
            c.OMSetBlendState(None, None, u32::MAX);
            c.OMSetDepthStencilState(None, 0);
            c.OMSetRenderTargets(Some(&[Some(card.target.clone())]), None);
            c.Draw(3, 0);
        }
    }
}

fn compile(entry: PCSTR, kind: PCSTR) -> Result<Vec<u8>> {
    let mut code: Option<ID3DBlob> = None;
    unsafe {
        D3DCompile(RECIPE.as_ptr().cast(), RECIPE.len(), None, None, None, entry, kind, 0, 0, &mut code, None)?;
        let code = need(code)?;
        Ok(slice::from_raw_parts(code.GetBufferPointer().cast::<u8>(), code.GetBufferSize()).to_vec())
    }
}

const _: () = assert!(mem::size_of::<f32>() == 4);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_fit_and_stay_even() {
        assert_eq!(fit(1920, 1080, 1080), (1920, 1080));
        assert_eq!(fit(3840, 2160, 1080), (1920, 1080));
        assert_eq!(fit(3440, 1440, 1080), (1920, 804));
        assert_eq!(fit(801, 601, 1080), (800, 600));
        assert_eq!(fit(1, 1, 720), (16, 16));
    }

    /// Four bands: blue, green, red and white, as 2.3 checks them too.
    fn bands(w: usize, h: usize) -> Vec<u8> {
        let colors = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 255, 255]];
        (0..h).flat_map(|_| (0..w).flat_map(|x| colors[x * 4 / w])).collect()
    }
    const EXPECTED: [[u8; 3]; 4] = [[32, 240, 118], [173, 42, 26], [63, 102, 240], [235, 128, 128]];

    fn check(planes: &[u8], w: usize, h: usize) {
        for (i, [y, u, v]) in EXPECTED.into_iter().enumerate() {
            let x = (w * (2 * i + 1) / 8) & !1;
            let at = w * h + h / 4 * w + x;
            for (is, wanted) in [(planes[h / 2 * w + x], y), (planes[at], u), (planes[at + 1], v)] {
                assert!(is.abs_diff(wanted) <= 2, "band {i}: {is} instead of {wanted}");
            }
        }
    }

    #[test]
    fn the_processor_gets_the_colors_right() {
        let mut to = vec![0; 160 * 90 * 3 / 2];
        convert(&bands(320, 180), 320 * 4, (320, 180), (160, 90), &mut to);
        check(&to, 160, 90);
    }

    #[test]
    #[ignore = "needs Direct3D"]
    fn the_graphics_card_gets_the_colors_right() {
        let mut g = Graphics::new().unwrap();
        g.shape((640, 360), 180).unwrap();
        assert_eq!((g.size(), g.about()), ((320, 180), "graphics card"));
        let picture = bands(640, 360);
        let first = D3D11_SUBRESOURCE_DATA { pSysMem: picture.as_ptr().cast(), SysMemPitch: 640 * 4, SysMemSlicePitch: 0 };
        let shape = describe(&g.shape.as_ref().unwrap().last);
        let mut texture = None;
        unsafe { g.device.CreateTexture2D(&shape, Some(&first), Some(&mut texture)).unwrap() };
        g.take(&texture.unwrap());
        let mut to = Vec::new();
        g.write(&mut to).unwrap();
        check(&to, 320, 180);
    }
}
