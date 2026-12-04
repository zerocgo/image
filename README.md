### image

[![CI](https://github.com/zerocgo/image/actions/workflows/ci.yml/badge.svg)](https://github.com/zerocgo/image/actions/workflows/ci.yml)
[![Go Reference](https://pkg.go.dev/badge/github.com/zerocgo/image.svg)](https://pkg.go.dev/github.com/zerocgo/image)

Zero-`cgo` Go bindings for [`image`](https://github.com/image-rs/image) and [`fast_image_resize`](https://github.com/Cykooz/fast_image_resize) powered by [`scarf`](https://github.com/ekesti/scarf).

Decodes, probes, encodes (`PNG`, `JPEG`, `WebP`, `GIF`, `BMP`, `ICO`, `TIFF`, `TGA`, `QOI`), and SIMD-resizes images with `CGO_ENABLED=0` across 64-bit `linux`, `darwin`, and `windows` (`amd64` and `arm64`).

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

thumb, err := image.ResizeNRGBA(img, 256, 256, image.ResizeFilterLanczos3{})
if err != nil {
	log.Fatal(err)
}

webpBytes, err := image.EncodeNRGBA(thumb, image.FormatWebp{}, 0)
```

For non-blocking background decoding with `context.Context` cancellation, use `image.DecodeAsync(ctx, rawBytes)`. For zero-copy resizing directly between caller-allocated RGBA8 slices, use `image.ResizeRgbaInto`.

### License

[MIT](LICENSE). Made by [Ray](https://github.com/so1ve) & [Ekesti Labs](https://github.com/ekesti) with ♥️
