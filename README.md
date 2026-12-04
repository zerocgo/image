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

Measured on Linux `amd64` (Ryzen 7 PRO 8840HS, Go 1.27.3 `CGO_ENABLED=0`, 1024×1024 realistic RGBA image, release `cdylib` with `lto = "thin"`):

| Workload | Native Rust | `zerocgo/image` | Pure Go (stdlib / `x/image`) | Speedup vs Go |
| --- | ---: | ---: | ---: | ---: |
| Resize 1024→256 (`Bilinear`) | `527 µs` | `589 µs` (`0 allocs`) | `12.28 ms` (`8.48 MB`) | **20.8×** |
| Resize 1024→256 (`Lanczos3` vs `CatmullRom`) | `1.63 ms` | `1.68 ms` (`0 allocs`) | `21.76 ms` (`8.55 MB`) | **13.0×** |
| PNG encode 1024×1024 | `8.73 ms` | `7.58 ms` (`96 B`) | `81.72 ms` (`1.78 MB`) | **10.8×** |
| PNG decode 1024×1024 | `7.05 ms` | `6.58 ms` (`143 B`) | `29.38 ms` (`4.25 MB`) | **4.5×** |
| JPEG decode 1024×1024 | `4.62 ms` | `4.84 ms` (`133 B`) | `15.69 ms` (`3.16 MB`) | **3.2×** |
| WebP decode 1024×1024 | `10.50 ms` | `10.27 ms` (`170 B`) | `27.00 ms` (`4.21 MB`) | **2.6×** |
| JPEG encode 1024×1024 (`q=85`) | `20.79 ms` | `20.49 ms` (`107 B`) | `33.98 ms` (`4.26 MB`) | **1.7×** |

### License

[MIT](LICENSE). Made by [Ray](https://github.com/so1ve) & [Ekesti Labs](https://github.com/ekesti) with ♥️
