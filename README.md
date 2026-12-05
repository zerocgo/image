### image

[![CI](https://github.com/zerocgo/image/actions/workflows/ci.yml/badge.svg)](https://github.com/zerocgo/image/actions/workflows/ci.yml)
[![Go Reference](https://pkg.go.dev/badge/github.com/zerocgo/image.svg)](https://pkg.go.dev/github.com/zerocgo/image)

Zero-`cgo` Go bindings for [`image`](https://github.com/image-rs/image) and [`fast_image_resize`](https://github.com/Cykooz/fast_image_resize) powered by [`scarf`](https://github.com/ekesti/scarf).

Decodes, probes (dimensions, format, and EXIF orientation), auto-orients, manipulates (`Crop`, `Rotate90/180/270`, `FlipHorizontal/Vertical`, `Grayscale`, `Blur`, `Brighten`, `Contrast`), decodes animated `GIF`/`WebP` frames, encodes (`PNG`, `JPEG`, `WebP`, `GIF`, `BMP`, `ICO`, `TIFF`, `TGA`, `QOI`), and SIMD-resizes images with `CGO_ENABLED=0` across 64-bit `linux`, `darwin`, and `windows` (`amd64` and `arm64`).

#### Usage

```sh
go get github.com/zerocgo/image
```

```go
info, err := image.Probe(rawBytes)
if err != nil {
	log.Fatal(err)
}

img, err := image.DecodeNRGBA(rawBytes)
if err != nil {
	log.Fatal(err)
}

thumb, err := image.ResizeNRGBA(img, 256, 256, image.ResizeFilterLanczos3)
if err != nil {
	log.Fatal(err)
}

webpBytes, err := image.EncodeNRGBA(thumb, image.FormatWebp, 0)
```

For streaming stdlib integration, use `image.DecodeReader(r)` and `image.EncodeWriter(w, img, format, quality)`.

For EXIF auto-orientation (e.g. smartphone photos), use `image.ProbeOrientation(rawBytes)` or `image.PixmapDecodeWithExif(rawBytes)`:

```go
pm, err := image.PixmapDecodeWithExif(jpegBytes)
if err != nil {
	log.Fatal(err)
}
defer pm.Close()

cropped, err := pm.Crop(0, 0, 512, 512)
if err != nil {
	log.Fatal(err)
}
defer cropped.Close()

gray := cropped.Grayscale()
defer gray.Close()
```

For animated `GIF` and `WebP` frame decoding, use `image.AnimationDecode(rawBytes)`:

```go
anim, err := image.AnimationDecode(gifBytes)
if err != nil {
	log.Fatal(err)
}
defer anim.Close()

for i := range anim.FrameCount() {
	meta, err := anim.FrameMeta(i)
	if err != nil {
		log.Fatal(err)
	}
	frame, err := anim.FramePixmap(i)
	if err != nil {
		log.Fatal(err)
	}
	defer frame.Close()
	_ = meta.DelayMs
}
```

For non-blocking background decoding with `context.Context` cancellation, use `image.DecodeAsync(ctx, rawBytes)`. For zero-copy resizing directly between caller-allocated RGBA8 slices, use `image.ResizeRgbaInto`.

#### Benchmarks

Measured on Linux `amd64` (Ryzen 7 PRO 8840HS, Go 1.27.3 `CGO_ENABLED=0`, 1024x1024 RGBA image, release `cdylib` with `lto = "fat"`, reproducible via `just bench`):

| Workload | `zerocgo/image` | Go stdlib (`image/*`) | Speedup vs stdlib |
| --- | ---: | ---: | ---: |
| Resize 1024->256 (`Bilinear`, `ResizeRgbaInto`) | `556 µs` (`0 allocs`) | - | - |
| Resize 1024->256 (`Lanczos3`, `ResizeRgbaInto`) | `1.45 ms` (`0 allocs`) | - | - |
| PNG encode 1024x1024 | `4.35 ms` (`96 B`) | `26.83 ms` (`1.16 MB`) | **6.2x** |
| PNG decode 1024x1024 | `4.96 ms` (`89 B`) | `12.28 ms` (`4.25 MB`) | **2.5x** |
| JPEG decode 1024x1024 | `3.09 ms` (`88 B`) | `6.22 ms` (`1.59 MB`) | **2.0x** |
| JPEG encode 1024x1024 (`q=85`) | `16.52 ms` (`107 B`) | `26.80 ms` (`4.21 MB`) | **1.6x** |
| WebP decode 1024x1024 | `7.19 ms` (`100 B`) | - | - |

### License

[MIT](LICENSE). Made by [Ray](https://github.com/so1ve) & [Ekesti Labs](https://github.com/ekesti) with ♥️
