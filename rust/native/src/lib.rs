use std::future::Future;
use std::io::Cursor;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::thread;

#[cfg(feature = "gif")]
use ::image::codecs::gif::GifDecoder;
#[cfg(feature = "jpeg")]
use ::image::codecs::jpeg::JpegEncoder;
#[cfg(feature = "webp")]
use ::image::codecs::webp::WebPDecoder;
use ::image::metadata::Orientation as RsOrientation;
#[cfg(any(feature = "gif", feature = "webp"))]
use ::image::{AnimationDecoder, Delay};
#[cfg(feature = "jpeg")]
use ::image::{ColorType, ImageEncoder};
use ::image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Rgba, RgbaImage, imageops};
#[cfg(feature = "resize")]
use fast_image_resize::images::{Image, ImageRef};
#[cfg(feature = "resize")]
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
    #[cfg(feature = "gif")]
    use super::GifDecoder;
    #[cfg(feature = "webp")]
    use super::WebPDecoder;
    #[cfg(any(feature = "gif", feature = "webp"))]
    use super::{AnimationDecoder, Delay};
    #[cfg(feature = "jpeg")]
    use super::{ColorType, ImageEncoder, JpegEncoder};
    use super::{
        Cursor, DynamicImage, ImageDecoder, ImageFormat, ImageReader, OffloadFuture, OwnedBytes,
        Rgba, RgbaImage, RsOrientation, imageops,
    };
    #[cfg(feature = "resize")]
    use super::{FilterType, Image, ImageRef, PixelType, ResizeAlg, ResizeOptions, Resizer};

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

    #[scarf(export)]
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Orientation {
        NoTransforms,
        Rotate90,
        Rotate180,
        Rotate270,
        FlipHorizontal,
        FlipVertical,
        Rotate90FlipH,
        Rotate270FlipH,
    }

    #[scarf(record)]
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct ImageInfo {
        pub width: u32,
        pub height: u32,
        pub format: Format,
    }

    #[scarf(pod)]
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct FrameMeta {
        pub width: u32,
        pub height: u32,
        pub delay_ms: u32,
        pub byte_len: usize,
    }

    #[scarf(export)]
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum ImageError {
        Decode(String),
        Encode(String),
        Resize(String),
        InvalidDimensions {
            width: u32,
            height: u32,
        },
        CropOutOfBounds {
            x: u32,
            y: u32,
            width: u32,
            height: u32,
            image_width: u32,
            image_height: u32,
        },
        FrameOutOfBounds {
            index: usize,
            count: usize,
        },
        BufferTooSmall {
            need: usize,
            got: usize,
        },
        UnsupportedFormat(String),
    }

    #[scarf(object)]
    pub struct Pixmap {
        inner: RgbaImage,
    }

    #[scarf(object)]
    pub struct Animation {
        frames: Vec<(RgbaImage, u32)>,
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

    fn orientation_from_rs(orientation: RsOrientation) -> Orientation {
        match orientation {
            RsOrientation::NoTransforms => Orientation::NoTransforms,
            RsOrientation::Rotate90 => Orientation::Rotate90,
            RsOrientation::Rotate180 => Orientation::Rotate180,
            RsOrientation::Rotate270 => Orientation::Rotate270,
            RsOrientation::FlipHorizontal => Orientation::FlipHorizontal,
            RsOrientation::FlipVertical => Orientation::FlipVertical,
            RsOrientation::Rotate90FlipH => Orientation::Rotate90FlipH,
            RsOrientation::Rotate270FlipH => Orientation::Rotate270FlipH,
        }
    }

    #[cfg(any(feature = "gif", feature = "webp"))]
    fn delay_to_ms(delay: Delay) -> u32 {
        let (numer, denom) = delay.numer_denom_ms();
        numer.checked_div(denom).unwrap_or(numer)
    }

    #[cfg(feature = "resize")]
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

    fn decode_rgba_with_exif(data: &[u8]) -> Result<RgbaImage, ImageError> {
        let reader = ImageReader::new(Cursor::new(data))
            .with_guessed_format()
            .map_err(|err| ImageError::Decode(err.to_string()))?;
        let mut decoder = reader
            .into_decoder()
            .map_err(|err| ImageError::Decode(err.to_string()))?;
        let orientation = decoder
            .orientation()
            .map_err(|err| ImageError::Decode(err.to_string()))?;
        let mut img = DynamicImage::from_decoder(decoder)
            .map_err(|err| ImageError::Decode(err.to_string()))?;
        img.apply_orientation(orientation);
        Ok(img.into_rgba8())
    }

    #[cfg(feature = "resize")]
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

    #[cfg(not(feature = "resize"))]
    #[allow(clippy::too_many_arguments)]
    fn resize_rgba_slices(
        _src: &[u8],
        _src_width: u32,
        _src_height: u32,
        _dst_width: u32,
        _dst_height: u32,
        _filter: ResizeFilter,
        _dst: &mut [u8],
    ) -> Result<usize, ImageError> {
        Err(ImageError::Resize(
            "zerocgo-image built without `resize` feature".to_string(),
        ))
    }

    impl Pixmap {
        #[scarf(export)]
        pub fn decode(data: &[u8]) -> Result<Self, ImageError> {
            Ok(Self {
                inner: decode_rgba(data)?,
            })
        }

        #[scarf(export)]
        pub fn decode_with_exif(data: &[u8]) -> Result<Self, ImageError> {
            Ok(Self {
                inner: decode_rgba_with_exif(data)?,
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
        pub fn crop(&self, x: u32, y: u32, width: u32, height: u32) -> Result<Self, ImageError> {
            if width == 0 || height == 0 {
                return Err(ImageError::InvalidDimensions { width, height });
            }
            let image_width = self.inner.width();
            let image_height = self.inner.height();
            let end_x = x.checked_add(width);
            let end_y = y.checked_add(height);
            let out_of_bounds = match (end_x, end_y) {
                (Some(ex), Some(ey)) => ex > image_width || ey > image_height,
                _ => true,
            };
            if out_of_bounds {
                return Err(ImageError::CropOutOfBounds {
                    x,
                    y,
                    width,
                    height,
                    image_width,
                    image_height,
                });
            }
            let cropped = imageops::crop_imm(&self.inner, x, y, width, height).to_image();
            Ok(Self { inner: cropped })
        }

        #[scarf(export)]
        pub fn rotate90(&self) -> Self {
            Self {
                inner: imageops::rotate90(&self.inner),
            }
        }

        #[scarf(export)]
        pub fn rotate180(&self) -> Self {
            Self {
                inner: imageops::rotate180(&self.inner),
            }
        }

        #[scarf(export)]
        pub fn rotate270(&self) -> Self {
            Self {
                inner: imageops::rotate270(&self.inner),
            }
        }

        #[scarf(export)]
        pub fn flip_horizontal(&self) -> Self {
            Self {
                inner: imageops::flip_horizontal(&self.inner),
            }
        }

        #[scarf(export)]
        pub fn flip_vertical(&self) -> Self {
            Self {
                inner: imageops::flip_vertical(&self.inner),
            }
        }

        #[scarf(export)]
        pub fn grayscale(&self) -> Self {
            Self {
                inner: imageops::grayscale_with_type_alpha::<Rgba<u8>, _>(&self.inner),
            }
        }

        #[scarf(export)]
        pub fn blur(&self, sigma: f32) -> Self {
            if !sigma.is_normal() || sigma <= 0.0 {
                return Self {
                    inner: self.inner.clone(),
                };
            }
            Self {
                inner: imageops::blur(&self.inner, sigma),
            }
        }

        #[scarf(export)]
        pub fn brighten(&self, value: i32) -> Self {
            Self {
                inner: imageops::brighten(&self.inner, value),
            }
        }

        #[scarf(export)]
        pub fn contrast(&self, c: f32) -> Self {
            if !c.is_finite() {
                return Self {
                    inner: self.inner.clone(),
                };
            }
            Self {
                inner: imageops::contrast(&self.inner, c),
            }
        }

        #[scarf(export)]
        pub fn encode(&self, format: Format, quality: u8) -> Result<OwnedBytes, ImageError> {
            let _ = quality;
            match format {
                Format::Jpeg => {
                    #[cfg(feature = "jpeg")]
                    {
                        let mut out = Vec::new();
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
                        Ok(OwnedBytes::from(out))
                    }
                    #[cfg(not(feature = "jpeg"))]
                    {
                        Err(ImageError::UnsupportedFormat(
                            "zerocgo-image built without `jpeg` feature".to_string(),
                        ))
                    }
                }
                Format::Png => {
                    #[cfg(feature = "png")]
                    {
                        let mut out = Vec::new();
                        self.inner
                            .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
                            .map_err(|err| ImageError::Encode(err.to_string()))?;
                        Ok(OwnedBytes::from(out))
                    }
                    #[cfg(not(feature = "png"))]
                    {
                        Err(ImageError::UnsupportedFormat(
                            "zerocgo-image built without `png` feature".to_string(),
                        ))
                    }
                }
                Format::Webp => {
                    #[cfg(feature = "webp")]
                    {
                        let mut out = Vec::new();
                        self.inner
                            .write_to(&mut Cursor::new(&mut out), ImageFormat::WebP)
                            .map_err(|err| ImageError::Encode(err.to_string()))?;
                        Ok(OwnedBytes::from(out))
                    }
                    #[cfg(not(feature = "webp"))]
                    {
                        Err(ImageError::UnsupportedFormat(
                            "zerocgo-image built without `webp` feature".to_string(),
                        ))
                    }
                }
                Format::Bmp => {
                    #[cfg(feature = "bmp")]
                    {
                        let mut out = Vec::new();
                        self.inner
                            .write_to(&mut Cursor::new(&mut out), ImageFormat::Bmp)
                            .map_err(|err| ImageError::Encode(err.to_string()))?;
                        Ok(OwnedBytes::from(out))
                    }
                    #[cfg(not(feature = "bmp"))]
                    {
                        Err(ImageError::UnsupportedFormat(
                            "zerocgo-image built without `bmp` feature".to_string(),
                        ))
                    }
                }
                Format::Gif => {
                    #[cfg(feature = "gif")]
                    {
                        let mut out = Vec::new();
                        self.inner
                            .write_to(&mut Cursor::new(&mut out), ImageFormat::Gif)
                            .map_err(|err| ImageError::Encode(err.to_string()))?;
                        Ok(OwnedBytes::from(out))
                    }
                    #[cfg(not(feature = "gif"))]
                    {
                        Err(ImageError::UnsupportedFormat(
                            "zerocgo-image built without `gif` feature".to_string(),
                        ))
                    }
                }
                Format::Ico => {
                    #[cfg(feature = "ico")]
                    {
                        let mut out = Vec::new();
                        self.inner
                            .write_to(&mut Cursor::new(&mut out), ImageFormat::Ico)
                            .map_err(|err| ImageError::Encode(err.to_string()))?;
                        Ok(OwnedBytes::from(out))
                    }
                    #[cfg(not(feature = "ico"))]
                    {
                        Err(ImageError::UnsupportedFormat(
                            "zerocgo-image built without `ico` feature".to_string(),
                        ))
                    }
                }
                Format::Tiff => {
                    #[cfg(feature = "tiff")]
                    {
                        let mut out = Vec::new();
                        self.inner
                            .write_to(&mut Cursor::new(&mut out), ImageFormat::Tiff)
                            .map_err(|err| ImageError::Encode(err.to_string()))?;
                        Ok(OwnedBytes::from(out))
                    }
                    #[cfg(not(feature = "tiff"))]
                    {
                        Err(ImageError::UnsupportedFormat(
                            "zerocgo-image built without `tiff` feature".to_string(),
                        ))
                    }
                }
                Format::Tga => {
                    #[cfg(feature = "tga")]
                    {
                        let mut out = Vec::new();
                        self.inner
                            .write_to(&mut Cursor::new(&mut out), ImageFormat::Tga)
                            .map_err(|err| ImageError::Encode(err.to_string()))?;
                        Ok(OwnedBytes::from(out))
                    }
                    #[cfg(not(feature = "tga"))]
                    {
                        Err(ImageError::UnsupportedFormat(
                            "zerocgo-image built without `tga` feature".to_string(),
                        ))
                    }
                }
                Format::Qoi => {
                    #[cfg(feature = "qoi")]
                    {
                        let mut out = Vec::new();
                        self.inner
                            .write_to(&mut Cursor::new(&mut out), ImageFormat::Qoi)
                            .map_err(|err| ImageError::Encode(err.to_string()))?;
                        Ok(OwnedBytes::from(out))
                    }
                    #[cfg(not(feature = "qoi"))]
                    {
                        Err(ImageError::UnsupportedFormat(
                            "zerocgo-image built without `qoi` feature".to_string(),
                        ))
                    }
                }
                Format::Unknown => Err(ImageError::UnsupportedFormat(
                    "cannot encode Format::Unknown".to_string(),
                )),
            }
        }
    }

    impl Animation {
        #[scarf(export)]
        pub fn decode(data: &[u8]) -> Result<Self, ImageError> {
            let reader = ImageReader::new(Cursor::new(data))
                .with_guessed_format()
                .map_err(|err| ImageError::Decode(err.to_string()))?;
            match reader.format() {
                #[cfg(feature = "gif")]
                Some(ImageFormat::Gif) => {
                    let decoder = GifDecoder::new(Cursor::new(data))
                        .map_err(|err| ImageError::Decode(err.to_string()))?;
                    let frames = decoder
                        .into_frames()
                        .collect_frames()
                        .map_err(|err| ImageError::Decode(err.to_string()))?;
                    let decoded = frames
                        .into_iter()
                        .map(|frame| {
                            let delay_ms = delay_to_ms(frame.delay());
                            (frame.into_buffer(), delay_ms)
                        })
                        .collect::<Vec<_>>();
                    if decoded.is_empty() {
                        return Err(ImageError::Decode("GIF contains no frames".to_string()));
                    }
                    Ok(Self { frames: decoded })
                }
                #[cfg(feature = "webp")]
                Some(ImageFormat::WebP) => {
                    let decoder = WebPDecoder::new(Cursor::new(data))
                        .map_err(|err| ImageError::Decode(err.to_string()))?;
                    if decoder.has_animation() {
                        let frames = decoder
                            .into_frames()
                            .collect_frames()
                            .map_err(|err| ImageError::Decode(err.to_string()))?;
                        let decoded = frames
                            .into_iter()
                            .map(|frame| {
                                let delay_ms = delay_to_ms(frame.delay());
                                (frame.into_buffer(), delay_ms)
                            })
                            .collect::<Vec<_>>();
                        if !decoded.is_empty() {
                            return Ok(Self { frames: decoded });
                        }
                    }
                    let img = decode_rgba(data)?;
                    Ok(Self {
                        frames: vec![(img, 0)],
                    })
                }
                _ => {
                    let img = reader
                        .decode()
                        .map_err(|err| ImageError::Decode(err.to_string()))?
                        .into_rgba8();
                    Ok(Self {
                        frames: vec![(img, 0)],
                    })
                }
            }
        }

        #[scarf(export)]
        pub fn frame_count(&self) -> usize {
            self.frames.len()
        }

        #[scarf(export)]
        pub fn frame_meta(&self, index: usize) -> Result<FrameMeta, ImageError> {
            let Some((img, delay_ms)) = self.frames.get(index) else {
                return Err(ImageError::FrameOutOfBounds {
                    index,
                    count: self.frames.len(),
                });
            };
            Ok(FrameMeta {
                width: img.width(),
                height: img.height(),
                delay_ms: *delay_ms,
                byte_len: img.as_raw().len(),
            })
        }

        #[scarf(export)]
        pub fn copy_frame_rgba_into(
            &self,
            index: usize,
            dst: &mut [u8],
        ) -> Result<usize, ImageError> {
            let Some((img, _)) = self.frames.get(index) else {
                return Err(ImageError::FrameOutOfBounds {
                    index,
                    count: self.frames.len(),
                });
            };
            let raw = img.as_raw();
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
        pub fn frame_pixmap(&self, index: usize) -> Result<Pixmap, ImageError> {
            let Some((img, _)) = self.frames.get(index) else {
                return Err(ImageError::FrameOutOfBounds {
                    index,
                    count: self.frames.len(),
                });
            };
            Ok(Pixmap { inner: img.clone() })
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
    pub fn probe_orientation(data: &[u8]) -> Result<Orientation, ImageError> {
        let reader = ImageReader::new(Cursor::new(data))
            .with_guessed_format()
            .map_err(|err| ImageError::Decode(err.to_string()))?;
        let mut decoder = reader
            .into_decoder()
            .map_err(|err| ImageError::Decode(err.to_string()))?;
        let orientation = decoder
            .orientation()
            .map_err(|err| ImageError::Decode(err.to_string()))?;
        Ok(orientation_from_rs(orientation))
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
    use ::image::codecs::gif::GifEncoder;
    use ::image::{Delay, Frame, Rgba, RgbaImage};

    use super::image::{
        Animation, Format, ImageError, Orientation, Pixmap, ResizeFilter, probe, probe_orientation,
    };

    fn inject_jpeg_exif_orientation(jpeg: &[u8], exif_orientation: u16) -> Vec<u8> {
        assert!(jpeg.len() >= 2 && jpeg[0] == 0xFF && jpeg[1] == 0xD8);
        // Build minimal little-endian TIFF/EXIF APP1 segment with Orientation
        // tag (0x0112).
        let mut tiff = Vec::new();
        tiff.extend_from_slice(b"Exif\0\0");
        tiff.extend_from_slice(&[0x49, 0x49, 42, 0]); // II + 42 LE
        tiff.extend_from_slice(&8u32.to_le_bytes()); // IFD0 offset
        tiff.extend_from_slice(&1u16.to_le_bytes()); // 1 IFD entry
        tiff.extend_from_slice(&0x0112u16.to_le_bytes()); // Tag: Orientation
        tiff.extend_from_slice(&3u16.to_le_bytes()); // Type: SHORT
        tiff.extend_from_slice(&1u32.to_le_bytes()); // Count: 1
        tiff.extend_from_slice(&exif_orientation.to_le_bytes()); // Value
        tiff.extend_from_slice(&0u16.to_le_bytes()); // Padding
        tiff.extend_from_slice(&0u32.to_le_bytes()); // Next IFD offset = 0

        let seg_len = (tiff.len() + 2) as u16;
        let mut out = Vec::with_capacity(jpeg.len() + tiff.len() + 4);
        out.extend_from_slice(&jpeg[..2]);
        out.extend_from_slice(&[0xFF, 0xE1]); // APP1
        out.extend_from_slice(&seg_len.to_be_bytes());
        out.extend_from_slice(&tiff);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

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

    #[test]
    fn crop_transforms_and_filters() {
        // 3x2 distinct pixels
        let pixels: Vec<u8> = vec![
            // y=0: (0,0)=R, (1,0)=G, (2,0)=B
            255, 0, 0, 128, 0, 255, 0, 200, 0, 0, 255, 255,
            // y=1: (0,1)=Y, (1,1)=C, (2,1)=M
            255, 255, 0, 100, 0, 255, 255, 150, 255, 0, 255, 255,
        ];
        let pm = Pixmap::from_rgba(3, 2, &pixels).unwrap();

        let cropped = pm.crop(1, 0, 2, 2).unwrap();
        assert_eq!(cropped.width(), 2);
        assert_eq!(cropped.height(), 2);
        assert_eq!(&cropped.rgba_bytes()[..4], &[0, 255, 0, 200]);

        assert!(matches!(
            pm.crop(2, 0, 2, 1),
            Err(ImageError::CropOutOfBounds { .. })
        ));
        assert!(matches!(
            pm.crop(0, 0, 0, 1),
            Err(ImageError::InvalidDimensions { .. })
        ));

        let r90 = pm.rotate90();
        assert_eq!((r90.width(), r90.height()), (2, 3));
        // Original (0,1)=Y moves to top-left (0,0) on 90° clockwise rotation.
        assert_eq!(&r90.rgba_bytes()[..4], &[255, 255, 0, 100]);

        let r180 = pm.rotate180();
        assert_eq!((r180.width(), r180.height()), (3, 2));
        assert_eq!(&r180.rgba_bytes()[..4], &[255, 0, 255, 255]);

        let r270 = pm.rotate270();
        assert_eq!((r270.width(), r270.height()), (2, 3));
        assert_eq!(&r270.rgba_bytes()[..4], &[0, 0, 255, 255]);

        let fh = pm.flip_horizontal();
        assert_eq!(&fh.rgba_bytes()[..4], &[0, 0, 255, 255]);

        let fv = pm.flip_vertical();
        assert_eq!(&fv.rgba_bytes()[..4], &[255, 255, 0, 100]);

        let gray = pm.grayscale();
        let gray_bytes = gray.rgba_bytes();
        assert_eq!(gray_bytes[0], gray_bytes[1]);
        assert_eq!(gray_bytes[1], gray_bytes[2]);
        assert_eq!(gray_bytes[3], 128);

        let blurred = pm.blur(1.0);
        assert_eq!((blurred.width(), blurred.height()), (3, 2));
        let blurred_zero = pm.blur(0.0);
        assert_eq!(&*blurred_zero.rgba_bytes(), &pixels[..]);

        let brighter = pm.brighten(20);
        assert_eq!(brighter.rgba_bytes()[1], 20);

        let contrasted = pm.contrast(10.0);
        assert_eq!((contrasted.width(), contrasted.height()), (3, 2));
    }

    #[test]
    fn exif_orientation_probe_and_decode() {
        let pixels = vec![10u8; 6 * 4 * 4];
        let pm = Pixmap::from_rgba(6, 4, &pixels).unwrap();
        let jpeg = pm.encode(Format::Jpeg, 90).unwrap();
        assert_eq!(probe_orientation(&jpeg).unwrap(), Orientation::NoTransforms);

        let oriented = inject_jpeg_exif_orientation(&jpeg, 6); // Rotate90
        assert_eq!(probe_orientation(&oriented).unwrap(), Orientation::Rotate90);

        let decoded = Pixmap::decode_with_exif(&oriented).unwrap();
        assert_eq!((decoded.width(), decoded.height()), (4, 6));
    }

    #[test]
    fn animated_gif_and_static_animation_decode() {
        let frame1 = Frame::from_parts(
            RgbaImage::from_pixel(4, 3, Rgba([255, 0, 0, 255])),
            0,
            0,
            Delay::from_numer_denom_ms(100, 1),
        );
        let frame2 = Frame::from_parts(
            RgbaImage::from_pixel(4, 3, Rgba([0, 0, 255, 255])),
            0,
            0,
            Delay::from_numer_denom_ms(200, 1),
        );
        let mut gif_bytes = Vec::new();
        {
            let mut enc = GifEncoder::new(&mut gif_bytes);
            enc.encode_frames([frame1, frame2]).unwrap();
        }

        let anim = Animation::decode(&gif_bytes).unwrap();
        assert_eq!(anim.frame_count(), 2);

        let m0 = anim.frame_meta(0).unwrap();
        assert_eq!(
            (m0.width, m0.height, m0.delay_ms, m0.byte_len),
            (4, 3, 100, 4 * 3 * 4)
        );
        let m1 = anim.frame_meta(1).unwrap();
        assert_eq!(
            (m1.width, m1.height, m1.delay_ms, m1.byte_len),
            (4, 3, 200, 4 * 3 * 4)
        );

        let mut buf = vec![0u8; m1.byte_len];
        let written = anim.copy_frame_rgba_into(1, &mut buf).unwrap();
        assert_eq!(written, m1.byte_len);
        assert_eq!(&buf[..4], &[0, 0, 255, 255]);

        let pm0 = anim.frame_pixmap(0).unwrap();
        assert_eq!(&pm0.rgba_bytes()[..4], &[255, 0, 0, 255]);

        assert!(matches!(
            anim.frame_meta(2),
            Err(ImageError::FrameOutOfBounds { index: 2, count: 2 })
        ));

        // Static PNG should decode as 1-frame animation with delay 0.
        let png = pm0.encode(Format::Png, 0).unwrap();
        let static_anim = Animation::decode(&png).unwrap();
        assert_eq!(static_anim.frame_count(), 1);
        assert_eq!(static_anim.frame_meta(0).unwrap().delay_ms, 0);
    }
}
