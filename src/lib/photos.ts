// Mindbench: desktop app for the Lumo Code coding agent.
// Copyright (C) 2026 wwoutt. Licensed under the GNU GPL v3 or later; see LICENSE.
//
// Photos for AIs that read images: made smaller first (a phone photo is several MB,
// an AI needs far less), as a JPEG `data:` address for chat.rs.

/** The long side of a photo sent with a question, and of the copy kept in the chat
 *  (shown, and sent again with later questions). */
export const PHOTO_MAX = 1600;
export const THUMB_MAX = 384;

/** The image at most `max` pixels on its long side, as a JPEG data address. */
export async function shrink(image: Blob, max: number, quality = 0.85): Promise<string> {
  const bmp = await createImageBitmap(image);
  const scale = Math.min(1, max / Math.max(bmp.width, bmp.height));
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(bmp.width * scale));
  canvas.height = Math.max(1, Math.round(bmp.height * scale));
  const g = canvas.getContext("2d");
  if (!g) throw new Error("no canvas");
  // White under transparent parts: JPEG has none.
  g.fillStyle = "#fff";
  g.fillRect(0, 0, canvas.width, canvas.height);
  g.drawImage(bmp, 0, 0, canvas.width, canvas.height);
  bmp.close();
  return canvas.toDataURL("image/jpeg", quality);
}

/** A photo to send: the one for the AI now, and the small one kept. */
export async function photoOf(image: Blob): Promise<{ full: string; thumb: string }> {
  return { full: await shrink(image, PHOTO_MAX), thumb: await shrink(image, THUMB_MAX, 0.7) };
}

/** A `data:image/…;base64,…` address as a Blob (fetch may not read data: addresses
 *  under the app's Content-Security-Policy). */
export function blobOfUrl(url: string): Blob {
  const m = /^data:([^;,]+);base64,(.*)$/s.exec(url);
  if (!m) throw new Error("not a data address");
  return blobOf(m[2], m[1]);
}

/** Base64 image data (an attachment) as a Blob. */
export function blobOf(base64: string, mimeType: string): Blob {
  const bytes = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
  return new Blob([bytes], { type: mimeType });
}
