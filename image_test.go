package image_test

import (
	"context"
	"errors"
	stdimage "image"
	"image/color"
	"os"
	"testing"

	scarf "github.com/ekesti/scarf/runtime"
	zimage "github.com/zerocgo/image"
)

func initTestLib(t *testing.T) {
	t.Helper()
	libPath := os.Getenv("SCARF_TEST_LIB")
	if libPath == "" {
		t.Skip("SCARF_TEST_LIB not set")
	}
	if err := zimage.Init(scarf.WithPath(libPath)); err != nil {
		t.Fatalf("image.Init: %v", err)
	}
}

func solidNRGBA(w, h int, c color.NRGBA) *stdimage.NRGBA {
	img := stdimage.NewNRGBA(stdimage.Rect(0, 0, w, h))
	for y := range h {
		for x := range w {
			img.SetNRGBA(x, y, c)
		}
	}
	return img
}

func TestEncodeProbeDecodeFormats(t *testing.T) {
	initTestLib(t)

	src := solidNRGBA(12, 8, color.NRGBA{R: 30, G: 150, B: 240, A: 255})

	for _, format := range []zimage.Format{
		zimage.FormatPng{},
		zimage.FormatWebp{},
		zimage.FormatJpeg{},
		zimage.FormatQoi{},
		zimage.FormatBmp{},
	} {
		encoded, err := zimage.EncodeNRGBA(src, format, 92)
		if err != nil {
			t.Fatalf("EncodeNRGBA(%v): %v", format, err)
		}
		info, err := zimage.Probe(encoded)
		if err != nil {
			t.Fatalf("Probe(%v): %v", format, err)
		}
		if info.Width != 12 || info.Height != 8 || info.Format != format {
			t.Fatalf("Probe(%v) = %+v", format, info)
		}
		decoded, err := zimage.DecodeNRGBA(encoded)
		if err != nil {
			t.Fatalf("DecodeNRGBA(%v): %v", format, err)
		}
		if decoded.Bounds().Dx() != 12 || decoded.Bounds().Dy() != 8 {
			t.Fatalf("DecodeNRGBA(%v) bounds = %v", format, decoded.Bounds())
		}
		got := decoded.NRGBAAt(6, 4)
		if format != (zimage.FormatJpeg{}) && got != (color.NRGBA{R: 30, G: 150, B: 240, A: 255}) {
			t.Fatalf("pixel mismatch for %v: got %+v", format, got)
		}
	}
}

func TestResizeAndAsyncDecodeAndErrors(t *testing.T) {
	initTestLib(t)

	src := solidNRGBA(16, 16, color.NRGBA{R: 200, G: 40, B: 80, A: 255})
	resized, err := zimage.ResizeNRGBA(src, 32, 24, zimage.ResizeFilterLanczos3{})
	if err != nil {
		t.Fatalf("ResizeNRGBA: %v", err)
	}
	if resized.Bounds().Dx() != 32 || resized.Bounds().Dy() != 24 {
		t.Fatalf("unexpected resized bounds: %v", resized.Bounds())
	}
	if px := resized.NRGBAAt(16, 12); px != (color.NRGBA{R: 200, G: 40, B: 80, A: 255}) {
		t.Fatalf("unexpected resized pixel: %+v", px)
	}

	pngBytes, err := zimage.EncodeNRGBA(src, zimage.FormatPng{}, 0)
	if err != nil {
		t.Fatalf("EncodeNRGBA: %v", err)
	}
	pm, err := zimage.DecodeAsync(context.Background(), pngBytes)
	if err != nil {
		t.Fatalf("DecodeAsync: %v", err)
	}
	defer pm.Close()
	if pm.Width() != 16 || pm.Height() != 16 {
		t.Fatalf("DecodeAsync size = %dx%d", pm.Width(), pm.Height())
	}

	// Typed errors
	_, err = zimage.Probe([]byte("not an image"))
	var decErr zimage.ImageErrorDecode
	if !errors.As(err, &decErr) {
		t.Fatalf("expected ImageErrorDecode, got %T %v", err, err)
	}

	_, err = zimage.ResizeRgbaInto(src.Pix, 16, 16, 8, 8, zimage.ResizeFilterBilinear{}, make([]byte, 4))
	var smallErr zimage.ImageErrorBufferTooSmall
	if !errors.As(err, &smallErr) {
		t.Fatalf("expected ImageErrorBufferTooSmall, got %T %v", err, err)
	}
	if smallErr.Need != 8*8*4 {
		t.Fatalf("unexpected needed bytes: %+v", smallErr)
	}
}
