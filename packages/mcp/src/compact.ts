import zlib from "node:zlib";

function decodeXmlEntities(raw: string): string {
  return raw
    .replaceAll("&quot;", '"')
    .replaceAll("&apos;", "'")
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">")
    .replaceAll("&amp;", "&");
}

function parseAttrs(raw: string): Record<string, string> {
  const attrs: Record<string, string> = {};
  const re = /([A-Za-z0-9_:-]+)="([^"]*)"/g;
  let m: RegExpExecArray | null;
  while ((m = re.exec(raw)) !== null) {
    attrs[m[1]] = decodeXmlEntities(m[2]);
  }
  return attrs;
}

function shortClass(cls: string): string {
  const idx = cls.lastIndexOf(".");
  return idx >= 0 ? cls.slice(idx + 1) : cls;
}

function shortId(resId: string): string {
  const idx = resId.indexOf(":id/");
  return idx >= 0 ? resId.slice(idx + 4) : resId;
}

function parseBounds(bounds: string): { cx: number; cy: number; rect: string } | null {
  const m = /^\[(-?\d+),(-?\d+)\]\[(-?\d+),(-?\d+)\]$/.exec(bounds.trim());
  if (!m) return null;
  const x1 = Number(m[1]);
  const y1 = Number(m[2]);
  const x2 = Number(m[3]);
  const y2 = Number(m[4]);
  return {
    cx: Math.round((x1 + x2) / 2),
    cy: Math.round((y1 + y2) / 2),
    rect: `[${x1},${y1},${x2},${y2}]`,
  };
}

/**
 * Compacts raw Android `uiautomator` XML by dropping empty layout containers
 * and redundant false boolean attributes while pre-computing tap center `(x,y)`.
 */
export function compactUiHierarchyXml(xml: string): string {
  const nodeRe = /<node\b([^>]*?)\/?>/g;
  const lines: string[] = [];
  let matchedAnyNode = false;
  let m: RegExpExecArray | null;

  while ((m = nodeRe.exec(xml)) !== null) {
    matchedAnyNode = true;
    const a = parseAttrs(m[1]);
    const text = (a.text ?? "").trim();
    const desc = (a["content-desc"] ?? "").trim();
    const resId = (a["resource-id"] ?? "").trim();
    const hint = (a.hint ?? "").trim();

    const flags: string[] = [];
    if (a.clickable === "true") flags.push("clickable");
    if (a["long-clickable"] === "true") flags.push("long-click");
    if (a.scrollable === "true") flags.push("scrollable");
    if (a.checkable === "true") flags.push(a.checked === "true" ? "checked" : "checkable");
    if (a.selected === "true") flags.push("selected");
    if (a.focused === "true") flags.push("focused");
    if (a.password === "true") flags.push("password");
    if (a.enabled === "false") flags.push("disabled");

    const interactive =
      a.clickable === "true" ||
      a["long-clickable"] === "true" ||
      a.scrollable === "true" ||
      a.checkable === "true" ||
      a.focused === "true";

    if (!text && !desc && !resId && !hint && !interactive) {
      continue;
    }

    const parts: string[] = [shortClass(a.class ?? "View")];
    if (text) parts.push(JSON.stringify(text));
    if (desc && desc !== text) parts.push(`desc=${JSON.stringify(desc)}`);
    if (hint && hint !== text) parts.push(`hint=${JSON.stringify(hint)}`);
    if (resId) parts.push(`id=${shortId(resId)}`);
    const pos = a.bounds ? parseBounds(a.bounds) : null;
    if (pos) parts.push(`@(${pos.cx},${pos.cy})`);
    if (flags.length > 0) parts.push(`[${flags.join(",")}]`);
    lines.push(parts.join(" "));
  }

  if (!matchedAnyNode) {
    return xml;
  }
  return lines.length > 0 ? lines.join("\n") : "(empty UI hierarchy)";
}

const PNG_SIG = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);

const CRC_TABLE = (() => {
  const table = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) {
      c = (c & 1) !== 0 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    }
    table[n] = c >>> 0;
  }
  return table;
})();

function crc32(buf: Buffer): number {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) {
    c = CRC_TABLE[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
  }
  return (c ^ 0xffffffff) >>> 0;
}

function pngChunk(type: string, data: Buffer): Buffer {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length, 0);
  const typeBuf = Buffer.from(type, "ascii");
  const crcBuf = Buffer.alloc(4);
  crcBuf.writeUInt32BE(crc32(Buffer.concat([typeBuf, data])), 0);
  return Buffer.concat([len, typeBuf, data, crcBuf]);
}

function paeth(a: number, b: number, c: number): number {
  const p = a + b - c;
  const pa = Math.abs(p - a);
  const pb = Math.abs(p - b);
  const pc = Math.abs(p - c);
  if (pa <= pb && pa <= pc) return a;
  if (pb <= pc) return b;
  return c;
}

/**
 * Downscales an 8-bit RGB/RGBA PNG (such as `adb screencap -p`) to `maxWidth`
 * using box averaging so inline MCP vision payloads stay small.
 * Falls back to original base64 if already small, invalid, or non-RGB/RGBA.
 */
export function downscalePngBase64(base64: string, maxWidth = 540): string {
  const raw = Buffer.from(base64, "base64");
  if (raw.length < 33 || !raw.subarray(0, 8).equals(PNG_SIG)) {
    return base64;
  }

  let width = 0;
  let height = 0;
  let bitDepth = 0;
  let colorType = 0;
  let interlace = 0;
  const idatParts: Buffer[] = [];

  let off = 8;
  while (off + 8 <= raw.length) {
    const len = raw.readUInt32BE(off);
    const type = raw.subarray(off + 4, off + 8).toString("ascii");
    const dataStart = off + 8;
    const dataEnd = dataStart + len;
    if (dataEnd + 4 > raw.length) return base64;

    if (type === "IHDR" && len >= 13) {
      width = raw.readUInt32BE(dataStart);
      height = raw.readUInt32BE(dataStart + 4);
      bitDepth = raw[dataStart + 8];
      colorType = raw[dataStart + 9];
      interlace = raw[dataStart + 12];
    } else if (type === "IDAT") {
      idatParts.push(raw.subarray(dataStart, dataEnd));
    } else if (type === "IEND") {
      break;
    }
    off = dataEnd + 4;
  }

  if (
    width <= maxWidth ||
    height === 0 ||
    bitDepth !== 8 ||
    (colorType !== 2 && colorType !== 6) ||
    interlace !== 0 ||
    idatParts.length === 0
  ) {
    return base64;
  }

  const bpp = colorType === 6 ? 4 : 3;
  const stride = width * bpp;
  let inflated: Buffer;
  try {
    inflated = zlib.inflateSync(Buffer.concat(idatParts));
  } catch {
    return base64;
  }
  if (inflated.length < height * (stride + 1)) {
    return base64;
  }

  const pixels = Buffer.allocUnsafe(height * stride);
  for (let y = 0; y < height; y++) {
    const rowIn = y * (stride + 1);
    const filter = inflated[rowIn];
    const rowOut = y * stride;
    const prevOut = (y - 1) * stride;
    for (let x = 0; x < stride; x++) {
      const val = inflated[rowIn + 1 + x];
      const left = x >= bpp ? pixels[rowOut + x - bpp] : 0;
      const up = y > 0 ? pixels[prevOut + x] : 0;
      const upLeft = y > 0 && x >= bpp ? pixels[prevOut + x - bpp] : 0;
      let recon = val;
      if (filter === 1) recon = (val + left) & 0xff;
      else if (filter === 2) recon = (val + up) & 0xff;
      else if (filter === 3) recon = (val + ((left + up) >>> 1)) & 0xff;
      else if (filter === 4) recon = (val + paeth(left, up, upLeft)) & 0xff;
      pixels[rowOut + x] = recon;
    }
  }

  const scale = maxWidth / width;
  const dstW = maxWidth;
  const dstH = Math.max(1, Math.round(height * scale));
  const dstStride = dstW * bpp;
  // Sub-filter each scanline (filter=1) for much tighter DEFLATE compression than filter=0.
  const outScanlines = Buffer.allocUnsafe(dstH * (dstStride + 1));

  for (let dy = 0; dy < dstH; dy++) {
    const sy0 = Math.min(height - 1, Math.floor((dy * height) / dstH));
    const sy1 = Math.max(sy0 + 1, Math.min(height, Math.floor(((dy + 1) * height) / dstH)));
    const outRow = dy * (dstStride + 1);
    outScanlines[outRow] = 1; // Sub filter

    let prevPx0 = 0;
    let prevPx1 = 0;
    let prevPx2 = 0;
    let prevPx3 = 0;
    for (let dx = 0; dx < dstW; dx++) {
      const sx0 = Math.min(width - 1, Math.floor((dx * width) / dstW));
      const sx1 = Math.max(sx0 + 1, Math.min(width, Math.floor(((dx + 1) * width) / dstW)));
      let s0 = 0;
      let s1 = 0;
      let s2 = 0;
      let s3 = 0;
      let count = 0;
      for (let sy = sy0; sy < sy1; sy++) {
        const base = sy * stride;
        for (let sx = sx0; sx < sx1; sx++) {
          const p = base + sx * bpp;
          s0 += pixels[p];
          s1 += pixels[p + 1];
          s2 += pixels[p + 2];
          if (bpp === 4) s3 += pixels[p + 3];
          count++;
        }
      }
      const c0 = Math.round(s0 / count);
      const c1 = Math.round(s1 / count);
      const c2 = Math.round(s2 / count);
      const dstPx = outRow + 1 + dx * bpp;
      outScanlines[dstPx] = (c0 - prevPx0) & 0xff;
      outScanlines[dstPx + 1] = (c1 - prevPx1) & 0xff;
      outScanlines[dstPx + 2] = (c2 - prevPx2) & 0xff;
      prevPx0 = c0;
      prevPx1 = c1;
      prevPx2 = c2;
      if (bpp === 4) {
        const c3 = Math.round(s3 / count);
        outScanlines[dstPx + 3] = (c3 - prevPx3) & 0xff;
        prevPx3 = c3;
      }
    }
  }

  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(dstW, 0);
  ihdr.writeUInt32BE(dstH, 4);
  ihdr[8] = 8;
  ihdr[9] = colorType;
  const idat = zlib.deflateSync(outScanlines, { level: 9 });
  const encoded = Buffer.concat([
    PNG_SIG,
    pngChunk("IHDR", ihdr),
    pngChunk("IDAT", idat),
    pngChunk("IEND", Buffer.alloc(0)),
  ]);

  if (encoded.length >= raw.length) {
    return base64;
  }
  return encoded.toString("base64");
}

