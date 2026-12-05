package image_test

import (
	"bytes"
	"context"
	"encoding/binary"
	"errors"
	stdimage "image"
	"image/color"
	"image/gif"
	"os"
	"testing"

	"github.com/ekesti/scarf"
	zimage "github.com/zerocgo/image"
)

func initTestLib(t testing.TB) {
	t.Helper()
	if libPath := os.Getenv("SCARF_TEST_LIB"); libPath != "" {
		if err := zimage.Init(scarf.WithPath(libPath)); err != nil {
			t.Fatalf("image.Init: %v", err)
		}
		return
	}
	if err := zimage.Init(); err != nil {
		if os.Getenv("SCARF_REQUIRE_EMBEDDED") != "" {
			t.Fatalf("image.Init (embedded): %v", err)
		}
		t.Skipf("SCARF_TEST_LIB not set and embedded library unavailable: %v", err)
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

func injectJPEGExifOrientation(t *testing.T, jpeg []byte, orientation uint16) []byte {
	t.Helper()
	if len(jpeg) < 2 || jpeg[0] != 0xFF || jpeg[1] != 0xD8 {
		t.Fatalf("not a valid JPEG header")
	}
	var tiff bytes.Buffer
	tiff.WriteString("Exif\x00\x00")
	tiff.Write([]byte{0x49, 0x49, 42, 0})                        // II + 42 LE
	_ = binary.Write(&tiff, binary.LittleEndian, uint32(8))      // IFD0 offset
	_ = binary.Write(&tiff, binary.LittleEndian, uint16(1))      // 1 entry
	_ = binary.Write(&tiff, binary.LittleEndian, uint16(0x0112)) // Orientation tag
	_ = binary.Write(&tiff, binary.LittleEndian, uint16(3))      // SHORT
	_ = binary.Write(&tiff, binary.LittleEndian, uint32(1))      // Count
	_ = binary.Write(&tiff, binary.LittleEndian, orientation)    // Value
	_ = binary.Write(&tiff, binary.LittleEndian, uint16(0))      // Padding
	_ = binary.Write(&tiff, binary.LittleEndian, uint32(0))      // Next IFD

	var out bytes.Buffer
	out.Write(jpeg[:2])
	out.Write([]byte{0xFF, 0xE1})
	_ = binary.Write(&out, binary.BigEndian, uint16(tiff.Len()+2))
	out.Write(tiff.Bytes())
	out.Write(jpeg[2:])
	return out.Bytes()
}

func TestEncodeProbeDecodeFormats(t *testing.T) {
	initTestLib(t)

	src := solidNRGBA(12, 8, color.NRGBA{R: 30, G: 150, B: 240, A: 255})

	for _, format := range []zimage.Format{
		zimage.FormatPng,
		zimage.FormatWebp,
		zimage.FormatJpeg,
		zimage.FormatGif,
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
		if format != zimage.FormatJpeg && format != zimage.FormatGif && got != (color.NRGBA{R: 30, G: 150, B: 240, A: 255}) {
			t.Fatalf("pixel mismatch for %v: got %+v", format, got)
		}
	}

	// Non-default optional formats return a typed UnsupportedFormat error when disabled.
	if _, err := zimage.EncodeNRGBA(src, zimage.FormatTiff, 0); err != nil {
		var unsup zimage.ImageErrorUnsupportedFormat
		if !errors.As(err, &unsup) {
			t.Fatalf("expected ImageErrorUnsupportedFormat for FormatTiff, got %T %v", err, err)
		}
	}
}

func TestDecodeReaderAndEncodeWriter(t *testing.T) {
	initTestLib(t)

	src := solidNRGBA(10, 6, color.NRGBA{R: 12, G: 180, B: 90, A: 220})
	var buf bytes.Buffer
	if err := zimage.EncodeWriter(&buf, src, zimage.FormatPng, 0); err != nil {
		t.Fatalf("EncodeWriter: %v", err)
	}
	decoded, err := zimage.DecodeReader(bytes.NewReader(buf.Bytes()))
	if err != nil {
		t.Fatalf("DecodeReader: %v", err)
	}
	if decoded.Bounds().Dx() != 10 || decoded.Bounds().Dy() != 6 {
		t.Fatalf("DecodeReader bounds = %v", decoded.Bounds())
	}
	if got := decoded.NRGBAAt(5, 3); got != (color.NRGBA{R: 12, G: 180, B: 90, A: 220}) {
		t.Fatalf("DecodeReader pixel = %+v", got)
	}
}

func TestResizeAndAsyncDecodeAndErrors(t *testing.T) {
	initTestLib(t)

	src := solidNRGBA(16, 16, color.NRGBA{R: 200, G: 40, B: 80, A: 255})
	resized, err := zimage.ResizeNRGBA(src, 32, 24, zimage.ResizeFilterLanczos3)
	if err != nil {
		t.Fatalf("ResizeNRGBA: %v", err)
	}
	if resized.Bounds().Dx() != 32 || resized.Bounds().Dy() != 24 {
		t.Fatalf("unexpected resized bounds: %v", resized.Bounds())
	}
	if px := resized.NRGBAAt(16, 12); px != (color.NRGBA{R: 200, G: 40, B: 80, A: 255}) {
		t.Fatalf("unexpected resized pixel: %+v", px)
	}

	pngBytes, err := zimage.EncodeNRGBA(src, zimage.FormatPng, 0)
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

	_, err = zimage.ResizeRgbaInto(src.Pix, 16, 16, 8, 8, zimage.ResizeFilterBilinear, make([]byte, 4))
	var smallErr zimage.ImageErrorBufferTooSmall
	if !errors.As(err, &smallErr) {
		t.Fatalf("expected ImageErrorBufferTooSmall, got %T %v", err, err)
	}
	if smallErr.Need != 8*8*4 {
		t.Fatalf("unexpected needed bytes: %+v", smallErr)
	}
}

func TestPixmapManipulation(t *testing.T) {
	initTestLib(t)

	// 3x2 distinct pixels:
	// (0,0)=R(a=128) (1,0)=G(a=200) (2,0)=B(a=255)
	// (0,1)=Y(a=100) (1,1)=C(a=150) (2,1)=M(a=255)
	pixels := []byte{
		255, 0, 0, 128, 0, 255, 0, 200, 0, 0, 255, 255,
		255, 255, 0, 100, 0, 255, 255, 150, 255, 0, 255, 255,
	}
	pm, err := zimage.PixmapFromRgba(3, 2, pixels)
	if err != nil {
		t.Fatalf("PixmapFromRgba: %v", err)
	}
	defer pm.Close()

	// Crop
	cropped, err := pm.Crop(1, 0, 2, 2)
	if err != nil {
		t.Fatalf("Crop: %v", err)
	}
	defer cropped.Close()
	if cropped.Width() != 2 || cropped.Height() != 2 {
		t.Fatalf("Crop size = %dx%d", cropped.Width(), cropped.Height())
	}
	croppedImg, err := cropped.ToNRGBA()
	if err != nil {
		t.Fatalf("cropped.ToNRGBA: %v", err)
	}
	if got := croppedImg.NRGBAAt(0, 0); got != (color.NRGBA{R: 0, G: 255, B: 0, A: 200}) {
		t.Fatalf("Crop (0,0) = %+v", got)
	}

	_, err = pm.Crop(2, 0, 2, 1)
	var cropErr zimage.ImageErrorCropOutOfBounds
	if !errors.As(err, &cropErr) {
		t.Fatalf("expected ImageErrorCropOutOfBounds, got %T %v", err, err)
	}

	_, err = pm.Crop(0, 0, 0, 1)
	var dimErr zimage.ImageErrorInvalidDimensions
	if !errors.As(err, &dimErr) {
		t.Fatalf("expected ImageErrorInvalidDimensions, got %T %v", err, err)
	}

	// Rotations
	r90 := pm.Rotate90()
	defer r90.Close()
	if r90.Width() != 2 || r90.Height() != 3 {
		t.Fatalf("Rotate90 size = %dx%d", r90.Width(), r90.Height())
	}
	r90Img, err := r90.ToNRGBA()
	if err != nil {
		t.Fatalf("r90.ToNRGBA: %v", err)
	}
	if got := r90Img.NRGBAAt(0, 0); got != (color.NRGBA{R: 255, G: 255, B: 0, A: 100}) {
		t.Fatalf("Rotate90 (0,0) = %+v", got)
	}

	r180 := pm.Rotate180()
	defer r180.Close()
	if r180.Width() != 3 || r180.Height() != 2 {
		t.Fatalf("Rotate180 size = %dx%d", r180.Width(), r180.Height())
	}
	r180Img, err := r180.ToNRGBA()
	if err != nil {
		t.Fatalf("r180.ToNRGBA: %v", err)
	}
	if got := r180Img.NRGBAAt(0, 0); got != (color.NRGBA{R: 255, G: 0, B: 255, A: 255}) {
		t.Fatalf("Rotate180 (0,0) = %+v", got)
	}

	r270 := pm.Rotate270()
	defer r270.Close()
	if r270.Width() != 2 || r270.Height() != 3 {
		t.Fatalf("Rotate270 size = %dx%d", r270.Width(), r270.Height())
	}
	r270Img, err := r270.ToNRGBA()
	if err != nil {
		t.Fatalf("r270.ToNRGBA: %v", err)
	}
	if got := r270Img.NRGBAAt(0, 0); got != (color.NRGBA{R: 0, G: 0, B: 255, A: 255}) {
		t.Fatalf("Rotate270 (0,0) = %+v", got)
	}

	// Flips
	fh := pm.FlipHorizontal()
	defer fh.Close()
	fhImg, err := fh.ToNRGBA()
	if err != nil {
		t.Fatalf("fh.ToNRGBA: %v", err)
	}
	if got := fhImg.NRGBAAt(0, 0); got != (color.NRGBA{R: 0, G: 0, B: 255, A: 255}) {
		t.Fatalf("FlipHorizontal (0,0) = %+v", got)
	}

	fv := pm.FlipVertical()
	defer fv.Close()
	fvImg, err := fv.ToNRGBA()
	if err != nil {
		t.Fatalf("fv.ToNRGBA: %v", err)
	}
	if got := fvImg.NRGBAAt(0, 0); got != (color.NRGBA{R: 255, G: 255, B: 0, A: 100}) {
		t.Fatalf("FlipVertical (0,0) = %+v", got)
	}

	// Grayscale preserves alpha and sets R==G==B
	gray := pm.Grayscale()
	defer gray.Close()
	grayImg, err := gray.ToNRGBA()
	if err != nil {
		t.Fatalf("gray.ToNRGBA: %v", err)
	}
	gp := grayImg.NRGBAAt(0, 0)
	if gp.R != gp.G || gp.G != gp.B || gp.A != 128 {
		t.Fatalf("Grayscale (0,0) = %+v", gp)
	}

	// Blur
	blurred := pm.Blur(1.5)
	defer blurred.Close()
	if blurred.Width() != 3 || blurred.Height() != 2 {
		t.Fatalf("Blur size = %dx%d", blurred.Width(), blurred.Height())
	}

	// Brighten
	bright := pm.Brighten(25)
	defer bright.Close()
	brightImg, err := bright.ToNRGBA()
	if err != nil {
		t.Fatalf("bright.ToNRGBA: %v", err)
	}
	if bp := brightImg.NRGBAAt(0, 0); bp.G != 25 || bp.A != 128 {
		t.Fatalf("Brighten (0,0) = %+v", bp)
	}

	// Contrast
	contrasted := pm.Contrast(15.0)
	defer contrasted.Close()
	if contrasted.Width() != 3 || contrasted.Height() != 2 {
		t.Fatalf("Contrast size = %dx%d", contrasted.Width(), contrasted.Height())
	}
}

func TestExifOrientationAndDecodeWithExif(t *testing.T) {
	initTestLib(t)

	src := solidNRGBA(8, 4, color.NRGBA{R: 90, G: 140, B: 210, A: 255})
	jpegBytes, err := zimage.EncodeNRGBA(src, zimage.FormatJpeg, 90)
	if err != nil {
		t.Fatalf("EncodeNRGBA(JPEG): %v", err)
	}

	orient, err := zimage.ProbeOrientation(jpegBytes)
	if err != nil {
		t.Fatalf("ProbeOrientation (plain): %v", err)
	}
	if orient != zimage.OrientationNoTransforms {
		t.Fatalf("plain JPEG orientation = %v, want OrientationNoTransforms", orient)
	}

	orientedJPEG := injectJPEGExifOrientation(t, jpegBytes, 6) // EXIF 6 = Rotate90
	orient, err = zimage.ProbeOrientation(orientedJPEG)
	if err != nil {
		t.Fatalf("ProbeOrientation (EXIF): %v", err)
	}
	if orient != zimage.OrientationRotate90 {
		t.Fatalf("EXIF JPEG orientation = %v, want OrientationRotate90", orient)
	}

	pm, err := zimage.PixmapDecodeWithExif(orientedJPEG)
	if err != nil {
		t.Fatalf("PixmapDecodeWithExif: %v", err)
	}
	defer pm.Close()
	if pm.Width() != 4 || pm.Height() != 8 {
		t.Fatalf("PixmapDecodeWithExif size = %dx%d, want 4x8", pm.Width(), pm.Height())
	}
}

func TestAnimationDecode(t *testing.T) {
	initTestLib(t)

	palette := color.Palette{
		color.RGBA{R: 255, G: 0, B: 0, A: 255},
		color.RGBA{R: 0, G: 255, B: 0, A: 255},
	}
	frame0 := stdimage.NewPaletted(stdimage.Rect(0, 0, 6, 4), palette)
	frame1 := stdimage.NewPaletted(stdimage.Rect(0, 0, 6, 4), palette)
	for i := range frame0.Pix {
		frame0.Pix[i] = 0
		frame1.Pix[i] = 1
	}

	var gifBuf bytes.Buffer
	if err := gif.EncodeAll(&gifBuf, &gif.GIF{
		Image: []*stdimage.Paletted{frame0, frame1},
		Delay: []int{10, 25}, // centiseconds => 100ms, 250ms
	}); err != nil {
		t.Fatalf("gif.EncodeAll: %v", err)
	}

	anim, err := zimage.AnimationDecode(gifBuf.Bytes())
	if err != nil {
		t.Fatalf("AnimationDecode: %v", err)
	}
	defer anim.Close()

	if anim.FrameCount() != 2 {
		t.Fatalf("FrameCount() = %d, want 2", anim.FrameCount())
	}

	m0, err := anim.FrameMeta(0)
	if err != nil {
		t.Fatalf("FrameMeta(0): %v", err)
	}
	if m0.Width != 6 || m0.Height != 4 || m0.DelayMs != 100 || m0.ByteLen != 6*4*4 {
		t.Fatalf("FrameMeta(0) = %+v", m0)
	}

	m1, err := anim.FrameMeta(1)
	if err != nil {
		t.Fatalf("FrameMeta(1): %v", err)
	}
	if m1.Width != 6 || m1.Height != 4 || m1.DelayMs != 250 || m1.ByteLen != 6*4*4 {
		t.Fatalf("FrameMeta(1) = %+v", m1)
	}

	buf := make([]byte, m1.ByteLen)
	n, err := anim.CopyFrameRgbaInto(1, buf)
	if err != nil {
		t.Fatalf("CopyFrameRgbaInto(1): %v", err)
	}
	if n != m1.ByteLen || buf[0] != 0 || buf[1] != 255 || buf[2] != 0 || buf[3] != 255 {
		t.Fatalf("CopyFrameRgbaInto(1) n=%d px=%v", n, buf[:4])
	}

	pm0, err := anim.FramePixmap(0)
	if err != nil {
		t.Fatalf("FramePixmap(0): %v", err)
	}
	defer pm0.Close()
	img0, err := pm0.ToNRGBA()
	if err != nil {
		t.Fatalf("pm0.ToNRGBA: %v", err)
	}
	if got := img0.NRGBAAt(0, 0); got != (color.NRGBA{R: 255, G: 0, B: 0, A: 255}) {
		t.Fatalf("FramePixmap(0) pixel = %+v", got)
	}

	// Out-of-bounds frame error
	_, err = anim.FrameMeta(2)
	var oobErr zimage.ImageErrorFrameOutOfBounds
	if !errors.As(err, &oobErr) {
		t.Fatalf("expected ImageErrorFrameOutOfBounds, got %T %v", err, err)
	}

	// Static PNG decoded as single-frame animation
	pngBytes, err := zimage.EncodeNRGBA(solidNRGBA(4, 4, color.NRGBA{R: 1, G: 2, B: 3, A: 255}), zimage.FormatPng, 0)
	if err != nil {
		t.Fatalf("EncodeNRGBA(PNG): %v", err)
	}
	staticAnim, err := zimage.AnimationDecode(pngBytes)
	if err != nil {
		t.Fatalf("AnimationDecode(PNG): %v", err)
	}
	defer staticAnim.Close()
	if staticAnim.FrameCount() != 1 {
		t.Fatalf("static FrameCount() = %d, want 1", staticAnim.FrameCount())
	}
	sm, err := staticAnim.FrameMeta(0)
	if err != nil {
		t.Fatalf("static FrameMeta(0): %v", err)
	}
	if sm.DelayMs != 0 || sm.Width != 4 || sm.Height != 4 {
		t.Fatalf("static FrameMeta(0) = %+v", sm)
	}
}
