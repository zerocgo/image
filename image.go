package image

import (
	stdimage "image"
	"io"
)

// DecodeNRGBA decodes any supported image format into a Go *image.NRGBA.
func DecodeNRGBA(data []byte) (*stdimage.NRGBA, error) {
	pm, err := PixmapDecode(data)
	if err != nil {
		return nil, err
	}
	defer pm.Close()
	return pm.ToNRGBA()
}

// DecodeReader reads all image bytes from r and decodes them into a Go *image.NRGBA.
func DecodeReader(r io.Reader) (*stdimage.NRGBA, error) {
	data, err := io.ReadAll(r)
	if err != nil {
		return nil, err
	}
	return DecodeNRGBA(data)
}

// ToNRGBA copies the pixmap's non-premultiplied RGBA8 pixels into a Go *image.NRGBA.
func (o *Pixmap) ToNRGBA() (*stdimage.NRGBA, error) {
	w := int(o.Width())
	h := int(o.Height())
	img := stdimage.NewNRGBA(stdimage.Rect(0, 0, w, h))
	if _, err := o.CopyRgbaInto(img.Pix); err != nil {
		return nil, err
	}
	return img, nil
}

// ResizeNRGBA resizes a Go *image.NRGBA using SIMD fast_image_resize without
// intermediate copies.
func ResizeNRGBA(src *stdimage.NRGBA, width, height uint32, filter ResizeFilter) (*stdimage.NRGBA, error) {
	b := src.Bounds()
	srcW := uint32(b.Dx())
	srcH := uint32(b.Dy())
	dst := stdimage.NewNRGBA(stdimage.Rect(0, 0, int(width), int(height)))
	if _, err := ResizeRgbaInto(src.Pix, srcW, srcH, width, height, filter, dst.Pix); err != nil {
		return nil, err
	}
	return dst, nil
}

// EncodeNRGBA encodes a Go *image.NRGBA into the requested format (quality 1-100
// applies to JPEG; 0 uses default quality 85).
func EncodeNRGBA(img *stdimage.NRGBA, format Format, quality uint8) ([]byte, error) {
	b := img.Bounds()
	pm, err := PixmapFromRgba(uint32(b.Dx()), uint32(b.Dy()), img.Pix)
	if err != nil {
		return nil, err
	}
	defer pm.Close()

	encoded, err := pm.Encode(format, quality)
	if err != nil {
		return nil, err
	}
	defer encoded.Close()

	out := make([]byte, len(encoded.Bytes()))
	copy(out, encoded.Bytes())
	return out, nil
}

// EncodeWriter encodes a Go *image.NRGBA into the requested format and writes
// the encoded bytes to w (quality 1-100 applies to JPEG; 0 uses default quality 85).
func EncodeWriter(w io.Writer, img *stdimage.NRGBA, format Format, quality uint8) error {
	b := img.Bounds()
	pm, err := PixmapFromRgba(uint32(b.Dx()), uint32(b.Dy()), img.Pix)
	if err != nil {
		return err
	}
	defer pm.Close()

	encoded, err := pm.Encode(format, quality)
	if err != nil {
		return err
	}
	defer encoded.Close()

	_, err = w.Write(encoded.Bytes())
	return err
}
