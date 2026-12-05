package image_test

import (
	"bytes"
	stdimage "image"
	"image/color"
	"image/jpeg"
	"image/png"
	"math"
	"testing"

	zimage "github.com/zerocgo/image"
)

func makeBenchImage(w, h int) *stdimage.NRGBA {
	img := stdimage.NewNRGBA(stdimage.Rect(0, 0, w, h))
	for y := range h {
		fy := float64(y) / float64(h)
		for x := range w {
			fx := float64(x) / float64(w)
			wave := 0.5 + 0.5*math.Sin(fx*18.0)*math.Cos(fy*14.0)
			r := uint8(255 * fx)
			g := uint8(255 * fy)
			b := uint8(255 * wave)
			img.SetNRGBA(x, y, color.NRGBA{R: r, G: g, B: b, A: 255})
		}
	}
	return img
}

func BenchmarkResize1024To256Bilinear(b *testing.B) {
	initTestLib(b)
	src := makeBenchImage(1024, 1024)
	dst := make([]byte, 256*256*4)
	b.ResetTimer()
	for b.Loop() {
		if _, err := zimage.ResizeRgbaInto(src.Pix, 1024, 1024, 256, 256, zimage.ResizeFilterBilinear, dst); err != nil {
			b.Fatalf("ResizeRgbaInto: %v", err)
		}
	}
}

func BenchmarkResize1024To256Lanczos3(b *testing.B) {
	initTestLib(b)
	src := makeBenchImage(1024, 1024)
	dst := make([]byte, 256*256*4)
	b.ResetTimer()
	for b.Loop() {
		if _, err := zimage.ResizeRgbaInto(src.Pix, 1024, 1024, 256, 256, zimage.ResizeFilterLanczos3, dst); err != nil {
			b.Fatalf("ResizeRgbaInto: %v", err)
		}
	}
}

func BenchmarkPNGEncode1024(b *testing.B) {
	initTestLib(b)
	src := makeBenchImage(1024, 1024)
	pm, err := zimage.PixmapFromRgba(1024, 1024, src.Pix)
	if err != nil {
		b.Fatalf("PixmapFromRgba: %v", err)
	}
	defer pm.Close()

	b.ResetTimer()
	for b.Loop() {
		ob, err := pm.Encode(zimage.FormatPng, 0)
		if err != nil {
			b.Fatalf("Encode PNG: %v", err)
		}
		ob.Close()
	}
}

func BenchmarkStdlibPNGEncode1024(b *testing.B) {
	src := makeBenchImage(1024, 1024)
	var buf bytes.Buffer
	b.ResetTimer()
	for b.Loop() {
		buf.Reset()
		if err := png.Encode(&buf, src); err != nil {
			b.Fatalf("png.Encode: %v", err)
		}
	}
}

func BenchmarkPNGDecode1024(b *testing.B) {
	initTestLib(b)
	src := makeBenchImage(1024, 1024)
	encoded, err := zimage.EncodeNRGBA(src, zimage.FormatPng, 0)
	if err != nil {
		b.Fatalf("EncodeNRGBA: %v", err)
	}
	b.ResetTimer()
	for b.Loop() {
		pm, err := zimage.PixmapDecode(encoded)
		if err != nil {
			b.Fatalf("PixmapDecode: %v", err)
		}
		pm.Close()
	}
}

func BenchmarkStdlibPNGDecode1024(b *testing.B) {
	src := makeBenchImage(1024, 1024)
	var buf bytes.Buffer
	if err := png.Encode(&buf, src); err != nil {
		b.Fatalf("png.Encode: %v", err)
	}
	encoded := buf.Bytes()
	b.ResetTimer()
	for b.Loop() {
		if _, err := png.Decode(bytes.NewReader(encoded)); err != nil {
			b.Fatalf("png.Decode: %v", err)
		}
	}
}

func BenchmarkJPEGEncode1024(b *testing.B) {
	initTestLib(b)
	src := makeBenchImage(1024, 1024)
	pm, err := zimage.PixmapFromRgba(1024, 1024, src.Pix)
	if err != nil {
		b.Fatalf("PixmapFromRgba: %v", err)
	}
	defer pm.Close()

	b.ResetTimer()
	for b.Loop() {
		ob, err := pm.Encode(zimage.FormatJpeg, 85)
		if err != nil {
			b.Fatalf("Encode JPEG: %v", err)
		}
		ob.Close()
	}
}

func BenchmarkStdlibJPEGEncode1024(b *testing.B) {
	src := makeBenchImage(1024, 1024)
	var buf bytes.Buffer
	opts := &jpeg.Options{Quality: 85}
	b.ResetTimer()
	for b.Loop() {
		buf.Reset()
		if err := jpeg.Encode(&buf, src, opts); err != nil {
			b.Fatalf("jpeg.Encode: %v", err)
		}
	}
}

func BenchmarkJPEGDecode1024(b *testing.B) {
	initTestLib(b)
	src := makeBenchImage(1024, 1024)
	encoded, err := zimage.EncodeNRGBA(src, zimage.FormatJpeg, 85)
	if err != nil {
		b.Fatalf("EncodeNRGBA: %v", err)
	}
	b.ResetTimer()
	for b.Loop() {
		pm, err := zimage.PixmapDecode(encoded)
		if err != nil {
			b.Fatalf("PixmapDecode: %v", err)
		}
		pm.Close()
	}
}

func BenchmarkStdlibJPEGDecode1024(b *testing.B) {
	src := makeBenchImage(1024, 1024)
	var buf bytes.Buffer
	if err := jpeg.Encode(&buf, src, &jpeg.Options{Quality: 85}); err != nil {
		b.Fatalf("jpeg.Encode: %v", err)
	}
	encoded := buf.Bytes()
	b.ResetTimer()
	for b.Loop() {
		if _, err := jpeg.Decode(bytes.NewReader(encoded)); err != nil {
			b.Fatalf("jpeg.Decode: %v", err)
		}
	}
}

func BenchmarkWebPDecode1024(b *testing.B) {
	initTestLib(b)
	src := makeBenchImage(1024, 1024)
	encoded, err := zimage.EncodeNRGBA(src, zimage.FormatWebp, 0)
	if err != nil {
		b.Fatalf("EncodeNRGBA WebP: %v", err)
	}
	b.ResetTimer()
	for b.Loop() {
		pm, err := zimage.PixmapDecode(encoded)
		if err != nil {
			b.Fatalf("PixmapDecode WebP: %v", err)
		}
		pm.Close()
	}
}
