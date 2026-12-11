//! Pictures for sessions: an app's icon, read from its program file, and a
//! track's cover, from the media session. Both are made small (64 px) and
//! encoded by Windows' own imaging (WIC through WinRT), so ima carries no
//! image library.
//!
//! Icons are read on a thread of their own, once per program; nothing is sent
//! from here. A picture only leaves the device when a session that was
//! allowed to be shared names it (see `App::send`).

use std::{
    mem::{size_of, zeroed},
    ptr::null_mut,
    sync::mpsc::{self, Sender},
    thread,
};

use ima_core::Art;
use windows::{
    core::Interface,
    Graphics::Imaging::{BitmapAlphaMode, BitmapBounds, BitmapDecoder, BitmapEncoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode},
    Storage::Streams::{DataReader, IRandomAccessStream, IRandomAccessStreamReference, InMemoryRandomAccessStream},
};
use windows_sys::Win32::{
    Graphics::Gdi::{CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS},
    System::Com::{CoInitializeEx, COINIT_MULTITHREADED},
    UI::{
        Shell::SHDefExtractIconW,
        WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO},
    },
};

use super::{update::sha256, util::wide};

/// Pictures are drawn at 32 px on a card; 64 keeps them sharp on a dense screen.
const SIZE: u32 = 64;

/// Starts the icon thread. Send it a program's (id, path); `report` is called
/// from that thread with the id and its icon, or None if it has none.
pub fn spawn(report: impl Fn(String, Option<Art>) + Send + 'static) -> Sender<(String, String)> {
    let (tx, rx) = mpsc::channel::<(String, String)>();
    let _ = thread::Builder::new().name("ima-art".into()).spawn(move || {
        unsafe { CoInitializeEx(null_mut(), COINIT_MULTITHREADED as u32) };
        while let Ok((app, path)) = rx.recv() {
            report(app, icon(&path));
        }
    });
    tx
}

/// Call once on a thread before [`cover`], if nothing else set it up for WinRT.
pub fn init_thread() {
    unsafe { CoInitializeEx(null_mut(), COINIT_MULTITHREADED as u32) };
}

/// A program's icon as a PNG, from the largest size that fits the limit.
pub fn icon(path: &str) -> Option<Art> {
    [SIZE, 48, 32].into_iter().find_map(|size| {
        let pixels = icon_pixels(path, size)?;
        let png = encode(BitmapEncoder::PngEncoderId().ok()?, BitmapAlphaMode::Straight, &pixels, size).map_err(|e| super::util::log(|| format!("icon failed: {e}"))).ok()?;
        Art::new("image/png", png.clone(), &sha256(&png)?)
    })
}

/// A track's cover as a JPEG, cut to a square from the middle.
pub fn cover(thumbnail: &IRandomAccessStreamReference) -> Option<Art> {
    let jpeg = (|| -> windows::core::Result<Vec<u8>> {
        let stream = thumbnail.OpenReadAsync()?.get()?.cast::<IRandomAccessStream>()?;
        let decoder = BitmapDecoder::CreateAsync(&stream)?.get()?;
        let (w, h) = (decoder.OrientedPixelWidth()?.max(1), decoder.OrientedPixelHeight()?.max(1));
        // Scale so the short side is SIZE, then keep the middle square.
        let (sw, sh) = if w < h { (SIZE, (h * SIZE).div_ceil(w)) } else { ((w * SIZE).div_ceil(h), SIZE) };
        let transform = BitmapTransform::new()?;
        transform.SetScaledWidth(sw)?;
        transform.SetScaledHeight(sh)?;
        transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
        transform.SetBounds(BitmapBounds { X: (sw - SIZE) / 2, Y: (sh - SIZE) / 2, Width: SIZE, Height: SIZE })?;
        let data = decoder
            .GetPixelDataTransformedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore, &transform, ExifOrientationMode::RespectExifOrientation, ColorManagementMode::DoNotColorManage)?
            .get()?
            .DetachPixelData()?;
        encode(BitmapEncoder::JpegEncoderId()?, BitmapAlphaMode::Ignore, &data, SIZE)
    })()
    .map_err(|e| super::util::log(|| format!("cover failed: {e}")))
    .ok()?;
    Art::new("image/jpeg", jpeg.clone(), &sha256(&jpeg)?)
}

/// Square BGRA pixels to a PNG or JPEG.
fn encode(encoder: windows::core::GUID, alpha: BitmapAlphaMode, pixels: &[u8], size: u32) -> windows::core::Result<Vec<u8>> {
    let out = InMemoryRandomAccessStream::new()?;
    let encoder = BitmapEncoder::CreateAsync(encoder, &out)?.get()?;
    encoder.SetPixelData(BitmapPixelFormat::Bgra8, alpha, size, size, 96.0, 96.0, pixels)?;
    encoder.FlushAsync()?.get()?;
    let len = out.Size()? as u32;
    let reader = DataReader::CreateDataReader(&out.GetInputStreamAt(0)?)?;
    reader.LoadAsync(len)?.get()?;
    let mut bytes = vec![0u8; len as usize];
    reader.ReadBytes(&mut bytes)?;
    Ok(bytes)
}

/// The icon Explorer shows for a program, as `size`×`size` BGRA with straight alpha.
fn icon_pixels(path: &str, size: u32) -> Option<Vec<u8>> {
    unsafe {
        let mut icon: HICON = null_mut();
        let hr = SHDefExtractIconW(wide(path).as_ptr(), 0, 0, &mut icon, null_mut(), size);
        if hr != 0 || icon.is_null() {
            super::util::log(|| format!("no icon in {path}: {hr:#x}"));
            return None;
        }
        let pixels = read_icon(icon, size);
        DestroyIcon(icon);
        pixels
    }
}

unsafe fn read_icon(icon: HICON, size: u32) -> Option<Vec<u8>> {
    let mut info: ICONINFO = zeroed();
    if GetIconInfo(icon, &mut info) == 0 {
        return None;
    }
    let dc = CreateCompatibleDC(null_mut());
    let read = |bitmap| {
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = size as i32;
        // Negative: rows top to bottom.
        bmi.bmiHeader.biHeight = -(size as i32);
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        let mut px = vec![0u8; (size * size * 4) as usize];
        let lines = GetDIBits(dc, bitmap, 0, size, px.as_mut_ptr().cast(), &mut bmi, DIB_RGB_COLORS);
        (lines == size as i32).then_some(px)
    };
    let color = if info.hbmColor.is_null() { None } else { read(info.hbmColor) };
    let mask = if color.as_ref().is_some_and(|px| px.chunks(4).all(|p| p[3] == 0)) && !info.hbmMask.is_null() { read(info.hbmMask) } else { None };
    DeleteDC(dc);
    if !info.hbmColor.is_null() {
        DeleteObject(info.hbmColor);
    }
    if !info.hbmMask.is_null() {
        DeleteObject(info.hbmMask);
    }
    let mut px = color?;
    // An old icon with no alpha: its mask says what is transparent.
    if let Some(mask) = mask {
        for (p, m) in px.chunks_mut(4).zip(mask.chunks(4)) {
            p[3] = if m[0] == 0 { 255 } else { 0 };
        }
    }
    px.chunks(4).any(|p| p[3] != 0).then_some(px)
}
