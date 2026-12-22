import { wallpaperThumbnail } from "$lib/api";

/**
 * An object URL for a package's `thumbnail.jpg`, or null when it has none or
 * it cannot be read. The caller revokes the URL when it is done with it.
 */
export async function wallpaperThumbnailUrl(id: string): Promise<string | null> {
  try {
    const bytes = await wallpaperThumbnail(id);
    return bytes ? URL.createObjectURL(new Blob([new Uint8Array(bytes)], { type: "image/jpeg" })) : null;
  } catch {
    return null;
  }
}
