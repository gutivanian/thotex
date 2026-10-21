// Make a PDF smaller in the browser: images are downscaled and re-encoded as
// JPEG, objects are packed into compressed object streams. Nothing leaves
// the browser. Images with transparency keep their size (the soft mask must
// still match) and colour-keyed, CMYK or indexed images are left alone.

import { PDFArray, PDFDocument, PDFName, PDFNumber, PDFRawStream, PDFDict, type PDFObject, type PDFRef } from 'pdf-lib';

export interface CompressOptions {
	/** Longest image side, in pixels. */
	maxSide: number;
	/** JPEG quality, 0..1. */
	quality: number;
}

export const PRESETS: Record<'small' | 'medium' | 'high', CompressOptions> = {
	small: { maxSide: 1200, quality: 0.6 },
	medium: { maxSide: 2000, quality: 0.75 },
	high: { maxSide: 3000, quality: 0.85 }
};

export interface CompressResult {
	bytes: Uint8Array;
	images: number;
	recompressed: number;
}

const N = (s: string) => PDFName.of(s);

function num(o: PDFObject | undefined): number | undefined {
	return o instanceof PDFNumber ? o.asNumber() : undefined;
}

async function inflate(data: Uint8Array): Promise<Uint8Array> {
	const stream = new Blob([data.slice()]).stream().pipeThrough(new DecompressionStream('deflate'));
	return new Uint8Array(await new Response(stream).arrayBuffer());
}

/** Undo PNG row predictors (DecodeParms /Predictor >= 10). */
function unpredict(data: Uint8Array, width: number, bpp: number): Uint8Array {
	const row = width * bpp;
	const rows = Math.floor(data.length / (row + 1));
	const out = new Uint8Array(rows * row);
	for (let y = 0; y < rows; y++) {
		const type = data[y * (row + 1)];
		const src = y * (row + 1) + 1;
		const dst = y * row;
		for (let x = 0; x < row; x++) {
			const raw = data[src + x];
			const left = x >= bpp ? out[dst + x - bpp] : 0;
			const up = y > 0 ? out[dst - row + x] : 0;
			const ul = y > 0 && x >= bpp ? out[dst - row + x - bpp] : 0;
			let v: number;
			switch (type) {
				case 1:
					v = raw + left;
					break;
				case 2:
					v = raw + up;
					break;
				case 3:
					v = raw + ((left + up) >> 1);
					break;
				case 4: {
					const p = left + up - ul;
					const pa = Math.abs(p - left);
					const pb = Math.abs(p - up);
					const pc = Math.abs(p - ul);
					v = raw + (pa <= pb && pa <= pc ? left : pb <= pc ? up : ul);
					break;
				}
				default:
					v = raw;
			}
			out[dst + x] = v & 0xff;
		}
	}
	return out;
}

/** Colour components of an image colour space we can decode, else null. */
function components(doc: PDFDocument, cs: PDFObject | undefined): number | null {
	if (cs === N('DeviceRGB')) return 3;
	if (cs === N('DeviceGray')) return 1;
	if (cs instanceof PDFArray && cs.size() === 2 && cs.get(0) === N('ICCBased')) {
		const icc = doc.context.lookup(cs.get(1));
		const n = icc instanceof PDFRawStream ? num(icc.dict.lookup(N('N'))) : undefined;
		return n === 3 || n === 1 ? n : null;
	}
	return null;
}

async function bitmapOf(doc: PDFDocument, s: PDFRawStream, w: number, h: number): Promise<ImageBitmap | null> {
	const dict = s.dict;
	const filter = dict.lookup(N('Filter'));
	const name = filter instanceof PDFName ? filter : filter instanceof PDFArray && filter.size() === 1 ? filter.get(0) : null;
	const comps = components(doc, dict.lookup(N('ColorSpace')));
	if (comps === null || dict.has(N('Decode'))) return null;
	if (name === N('DCTDecode')) {
		return createImageBitmap(new Blob([s.contents.slice()], { type: 'image/jpeg' }));
	}
	if (name !== N('FlateDecode') || num(dict.lookup(N('BitsPerComponent'))) !== 8) return null;
	let raw = await inflate(s.contents);
	const parms = dict.lookup(N('DecodeParms'));
	const predictor = parms instanceof PDFDict ? (num(parms.lookup(N('Predictor'))) ?? 1) : 1;
	if (predictor >= 10) raw = unpredict(raw, w, comps);
	else if (predictor !== 1) return null;
	if (raw.length < w * h * comps) return null;
	const rgba = new Uint8ClampedArray(w * h * 4);
	for (let i = 0, j = 0; i < w * h; i++, j += comps) {
		const o = i * 4;
		rgba[o] = raw[j];
		rgba[o + 1] = comps === 3 ? raw[j + 1] : raw[j];
		rgba[o + 2] = comps === 3 ? raw[j + 2] : raw[j];
		rgba[o + 3] = 255;
	}
	return createImageBitmap(new ImageData(rgba, w, h));
}

async function jpeg(bitmap: ImageBitmap, w: number, h: number, quality: number): Promise<Uint8Array | null> {
	const canvas = document.createElement('canvas');
	canvas.width = w;
	canvas.height = h;
	const ctx = canvas.getContext('2d');
	if (!ctx) return null;
	ctx.fillStyle = '#fff';
	ctx.fillRect(0, 0, w, h);
	ctx.imageSmoothingQuality = 'high';
	ctx.drawImage(bitmap, 0, 0, w, h);
	const blob = await new Promise<Blob | null>((r) => canvas.toBlob(r, 'image/jpeg', quality));
	return blob ? new Uint8Array(await blob.arrayBuffer()) : null;
}

export async function compressPdf(
	input: ArrayBuffer,
	opts: CompressOptions,
	onProgress?: (done: number, total: number) => void
): Promise<CompressResult> {
	const doc = await PDFDocument.load(input, { updateMetadata: false });
	const ctx = doc.context;
	const imgs = ctx
		.enumerateIndirectObjects()
		.filter(([, o]) => o instanceof PDFRawStream && o.dict.lookup(N('Subtype')) === N('Image')) as [PDFRef, PDFRawStream][];
	let recompressed = 0;
	for (let i = 0; i < imgs.length; i++) {
		onProgress?.(i, imgs.length);
		const [ref, s] = imgs[i];
		const dict = s.dict;
		const w = num(dict.lookup(N('Width')));
		const h = num(dict.lookup(N('Height')));
		// Colour-keyed / stencil masks need exact pixels; image masks are 1-bit.
		if (!w || !h || dict.has(N('Mask')) || dict.lookup(N('ImageMask')) !== undefined) continue;
		let bitmap: ImageBitmap | null = null;
		try {
			bitmap = await bitmapOf(doc, s, w, h);
		} catch {
			bitmap = null;
		}
		if (!bitmap) continue;
		const masked = dict.has(N('SMask'));
		const scale = masked ? 1 : Math.min(1, opts.maxSide / Math.max(w, h));
		const nw = Math.max(1, Math.round(w * scale));
		const nh = Math.max(1, Math.round(h * scale));
		const out = await jpeg(bitmap, nw, nh, opts.quality);
		bitmap.close();
		if (!out || out.length >= s.contents.length * 0.9) continue;
		const replacement = ctx.stream(out, {
			Type: 'XObject',
			Subtype: 'Image',
			Width: nw,
			Height: nh,
			ColorSpace: 'DeviceRGB',
			BitsPerComponent: 8,
			Filter: 'DCTDecode'
		});
		const smask = dict.get(N('SMask'));
		if (smask) replacement.dict.set(N('SMask'), smask);
		const interpolate = dict.get(N('Interpolate'));
		if (interpolate) replacement.dict.set(N('Interpolate'), interpolate);
		ctx.assign(ref, replacement);
		recompressed++;
	}
	onProgress?.(imgs.length, imgs.length);
	const bytes = await doc.save({ useObjectStreams: true });
	return { bytes, images: imgs.length, recompressed };
}
