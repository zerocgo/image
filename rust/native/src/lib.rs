use std::future::Future;
use std::io::Cursor;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::thread;

use ::image::codecs::jpeg::JpegEncoder;
use ::image::{ColorType, ImageEncoder, ImageFormat, ImageReader, RgbaImage};
use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use scarf::OwnedBytes;

struct OffloadState<T> {
    result: Option<T>,
    waker: Option<Waker>,
}

struct OffloadFuture<F, T> {
    job: Option<F>,
    state: Arc<Mutex<OffloadState<T>>>,
}

impl<F, T> Unpin for OffloadFuture<F, T> {}

impl<F, T> OffloadFuture<F, T>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    fn new(job: F) -> Self {
        Self {
            job: Some(job),
            state: Arc::new(Mutex::new(OffloadState {
                result: None,
                waker: None,
            })),
        }
    }
}

impl<F, T> Future for OffloadFuture<F, T>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    type Output = T;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        {
            let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(value) = state.result.take() {
                return Poll::Ready(value);
            }
            state.waker = Some(cx.waker().clone());
        }

        if let Some(job) = self.job.take() {
            let state = Arc::clone(&self.state);
            thread::spawn(move || {
                let value = job();
                let waker = {
                    let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
                    guard.result = Some(value);
                    guard.waker.take()
                };
                if let Some(waker) = waker {
                    waker.wake();
                }
            });
        }

        Poll::Pending
    }
}

#[scarf::bridge]
#[allow(clippy::needless_pass_by_value)]
pub mod image {
    use super::{
        ColorType, Cursor, FilterType, Image, ImageEncoder, ImageFormat, ImageReader, ImageRef,
        JpegEncoder, OffloadFuture, OwnedBytes, PixelType, ResizeAlg, ResizeOptions, Resizer,
        RgbaImage,
    };

    #[scarf(export)]
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Format {
        Png,
        Jpeg,
        Gif,
        Webp,
        Bmp,
        Ico,
        Tiff,
        Tga,
        Qoi,
        Unknown,
    }

    #[scarf(export)]
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ResizeFilter {
        Nearest,
        Bilinear,
        CatmullRom,
        Mitchell,
        Lanczos3,
    }

    #[scarf(record)]
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct ImageInfo {
        pub width: u32,
        pub height: u32,
        pub format: Format,
    }

    #[scarf(export)]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum ImageError {
        Decode(String),
        Encode(String),
        Resize(String),
        InvalidDimensions { width: u32, height: u32 },
        BufferTooSmall { need: usize, got: usize },
        UnsupportedFormat(String),
    }

    #[scarf(object)]
    pub struct Pixmap {
        inner: RgbaImage,
    }

    fn format_from_rs(fmt: Option<ImageFormat>) -> Format {
        match fmt {
            Some(ImageFormat::Png) => Format::Png,
            Some(ImageFormat::Jpeg) => Format::Jpeg,
            Some(ImageFormat::Gif) => Format::Gif,
            Some(ImageFormat::WebP) => Format::Webp,
            Some(ImageFormat::Bmp) => Format::Bmp,
            Some(ImageFormat::Ico) => Format::Ico,
            Some(ImageFormat::Tiff) => Format::Tiff,
            Some(ImageFormat::Tga) => Format::Tga,
            Some(ImageFormat::Qoi) => Format::Qoi,
            _ => Format::Unknown,
        }
    }

    fn resize_alg(filter: ResizeFilter) -> ResizeAlg {
        match filter {
            ResizeFilter::Nearest => ResizeAlg::Nearest,
            ResizeFilter::Bilinear => ResizeAlg::Convolution(FilterType::Bilinear),
            ResizeFilter::CatmullRom => ResizeAlg::Convolution(FilterType::CatmullRom),
            ResizeFilter::Mitchell => ResizeAlg::Convolution(FilterType::Mitchell),
            ResizeFilter::Lanczos3 => ResizeAlg::Convolution(FilterType::Lanczos3),
        }
    }

    fn checked_rgba_len(width: u32, height: u32) -> Result<usize, ImageError> {
        if width == 0 || height == 0 {
            return Err(ImageError::InvalidDimensions { width, height });
        }
        (width as usize)
            .checked_mul(height as usize)
            .and_then(|px| px.checked_mul(4))
            .ok_or(ImageError::InvalidDimensions { width, height })
    }

    fn decode_rgba(data: &[u8]) -> Result<RgbaImage, ImageError> {
        let reader = ImageReader::new(Cursor::new(data))
            .with_guessed_format()
            .map_err(|err| ImageError::Decode(err.to_string()))?;
        let img = reader
            .decode()
            .map_err(|err| ImageError::Decode(err.to_string()))?;
        Ok(img.into_rgba8())
    }

    fn resize_rgba_slices(
        src: &[u8],
        src_width: u32,
        src_height: u32,
        dst_width: u32,
        dst_height: u32,
        filter: ResizeFilter,
        dst: &mut [u8],
    ) -> Result<usize, ImageError> {
        let src_need = checked_rgba_len(src_width, src_height)?;
        if src.len() < src_need {
            return Err(ImageError::BufferTooSmall {
                need: src_need,
                got: src.len(),
            });
        }
        let dst_need = checked_rgba_len(dst_width, dst_height)?;
        if dst.len() < dst_need {
            return Err(ImageError::BufferTooSmall {
                need: dst_need,
                got: dst.len(),
            });
        }
        let src_view = ImageRef::new(src_width, src_height, &src[..src_need], PixelType::U8x4)
            .map_err(|err| ImageError::Resize(err.to_string()))?;
        let mut dst_view =
            Image::from_slice_u8(dst_width, dst_height, &mut dst[..dst_need], PixelType::U8x4)
                .map_err(|err| ImageError::Resize(err.to_string()))?;
        let mut resizer = Resizer::new();
        resizer
            .resize(
                &src_view,
                &mut dst_view,
                &ResizeOptions::new().resize_alg(resize_alg(filter)),
            )
            .map_err(|err| ImageError::Resize(err.to_string()))?;
        Ok(dst_need)
    }

    impl Pixmap {
        #[scarf(export)]
        pub fn decode(data: &[u8]) -> Result<Self, ImageError> {
            Ok(Self {
                inner: decode_rgba(data)?,
            })
        }

        #[scarf(export)]
        pub fn from_rgba(width: u32, height: u32, pixels: &[u8]) -> Result<Self, ImageError> {
            let need = checked_rgba_len(width, height)?;
            if pixels.len() < need {
                return Err(ImageError::BufferTooSmall {
                    need,
                    got: pixels.len(),
                });
            }
            let inner = RgbaImage::from_raw(width, height, pixels[..need].to_vec())
                .ok_or(ImageError::InvalidDimensions { width, height })?;
            Ok(Self { inner })
        }

        #[scarf(export)]
        pub fn width(&self) -> u32 {
            self.inner.width()
        }

        #[scarf(export)]
        pub fn height(&self) -> u32 {
            self.inner.height()
        }

        #[scarf(export)]
        pub fn byte_len(&self) -> usize {
            self.inner.as_raw().len()
        }

        #[scarf(export)]
        pub fn copy_rgba_into(&self, dst: &mut [u8]) -> Result<usize, ImageError> {
            let raw = self.inner.as_raw();
            if dst.len() < raw.len() {
                return Err(ImageError::BufferTooSmall {
                    need: raw.len(),
                    got: dst.len(),
                });
            }
            dst[..raw.len()].copy_from_slice(raw);
            Ok(raw.len())
        }

        #[scarf(export)]
        pub fn rgba_bytes(&self) -> OwnedBytes {
            OwnedBytes::from(self.inner.as_raw().clone())
        }

        #[scarf(export)]
        pub fn resize(
            &self,
            width: u32,
            height: u32,
            filter: ResizeFilter,
        ) -> Result<Self, ImageError> {
            let dst_need = checked_rgba_len(width, height)?;
            let mut dst = vec![0u8; dst_need];
            resize_rgba_slices(
                self.inner.as_raw(),
                self.inner.width(),
                self.inner.height(),
                width,
                height,
                filter,
                &mut dst,
            )?;
            let inner = RgbaImage::from_raw(width, height, dst)
                .ok_or(ImageError::InvalidDimensions { width, height })?;
            Ok(Self { inner })
        }

        #[scarf(export)]
        pub fn encode(&self, format: Format, quality: u8) -> Result<OwnedBytes, ImageError> {
            let mut out = Vec::new();
            match format {
                Format::Jpeg => {
                    let q = if quality == 0 { 85 } else { quality.min(100) };
                    let raw = self.inner.as_raw();
                    let mut rgb = Vec::with_capacity((raw.len() / 4) * 3);
                    for px in raw.as_chunks::<4>().0 {
                        rgb.extend_from_slice(&px[..3]);
                    }
                    let encoder = JpegEncoder::new_with_quality(&mut out, q);
                    encoder
                        .write_image(
                            &rgb,
                            self.inner.width(),
                            self.inner.height(),
                            ColorType::Rgb8.into(),
                        )
                        .map_err(|err| ImageError::Encode(err.to_string()))?;
                }
                Format::Png => {
                    self.inner
                        .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
                        .map_err(|err| ImageError::Encode(err.to_string()))?;
                }
                Format::Webp => {
                    self.inner
                        .write_to(&mut Cursor::new(&mut out), ImageFormat::WebP)
                        .map_err(|err| ImageError::Encode(err.to_string()))?;
                }
                Format::Bmp => {
                    self.inner
                        .write_to(&mut Cursor::new(&mut out), ImageFormat::Bmp)
                        .map_err(|err| ImageError::Encode(err.to_string()))?;
                }
                Format::Gif => {
                    self.inner
                        .write_to(&mut Cursor::new(&mut out), ImageFormat::Gif)
                        .map_err(|err| ImageError::Encode(err.to_string()))?;
                }
                Format::Ico => {
                    self.inner
                        .write_to(&mut Cursor::new(&mut out), ImageFormat::Ico)
                        .map_err(|err| ImageError::Encode(err.to_string()))?;
                }
                Format::Tiff => {
                    self.inner
                        .write_to(&mut Cursor::new(&mut out), ImageFormat::Tiff)
                        .map_err(|err| ImageError::Encode(err.to_string()))?;
                }
                Format::Tga => {
                    self.inner
                        .write_to(&mut Cursor::new(&mut out), ImageFormat::Tga)
                        .map_err(|err| ImageError::Encode(err.to_string()))?;
                }
                Format::Qoi => {
                    self.inner
                        .write_to(&mut Cursor::new(&mut out), ImageFormat::Qoi)
                        .map_err(|err| ImageError::Encode(err.to_string()))?;
                }
                Format::Unknown => {
                    return Err(ImageError::UnsupportedFormat(
                        "cannot encode Format::Unknown".to_string(),
                    ));
                }
            }
            Ok(OwnedBytes::from(out))
        }
    }

    #[scarf(export)]
    pub fn probe(data: &[u8]) -> Result<ImageInfo, ImageError> {
        let reader = ImageReader::new(Cursor::new(data))
            .with_guessed_format()
            .map_err(|err| ImageError::Decode(err.to_string()))?;
        let format = format_from_rs(reader.format());
        let (width, height) = reader
            .into_dimensions()
            .map_err(|err| ImageError::Decode(err.to_string()))?;
        Ok(ImageInfo {
            width,
            height,
            format,
        })
    }

    #[scarf(export)]
    pub async fn decode_async(data: Vec<u8>) -> Result<Pixmap, ImageError> {
        OffloadFuture::new(move || {
            Ok(Pixmap {
                inner: decode_rgba(&data)?,
            })
        })
        .await
    }

    #[scarf(export)]
    #[allow(clippy::too_many_arguments)]
    pub fn resize_rgba_into(
        src: &[u8],
        src_width: u32,
        src_height: u32,
        dst_width: u32,
        dst_height: u32,
        filter: ResizeFilter,
        dst: &mut [u8],
    ) -> Result<usize, ImageError> {
        resize_rgba_slices(
            src, src_width, src_height, dst_width, dst_height, filter, dst,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::image::*;

    #[test]
    fn round_trip_png_webp_jpeg_and_resize() {
        let mut pixels = vec![0u8; 4 * 4 * 4];
        for px in pixels.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[20, 120, 220, 255]);
        }
        let pm = Pixmap::from_rgba(4, 4, &pixels).unwrap();
        let png = pm.encode(Format::Png, 0).unwrap();
        let info = probe(&png).unwrap();
        assert_eq!(info.width, 4);
        assert_eq!(info.height, 4);
        assert_eq!(info.format, Format::Png);

        let webp = pm.encode(Format::Webp, 0).unwrap();
        assert_eq!(probe(&webp).unwrap().format, Format::Webp);

        let jpeg = pm.encode(Format::Jpeg, 90).unwrap();
        assert_eq!(probe(&jpeg).unwrap().format, Format::Jpeg);

        let resized = pm.resize(8, 8, ResizeFilter::Lanczos3).unwrap();
        assert_eq!(resized.width(), 8);
        assert_eq!(resized.height(), 8);
        let bytes = resized.rgba_bytes();
        assert_eq!(&bytes[..4], &[20, 120, 220, 255]);
    }
}
