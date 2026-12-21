/** Formats a byte count into GB (when >= 256 MB) or MB for crisp developer telemetry. */
export function formatStorageBytes(bytes: number): string {
  const mb = bytes / (1024 * 1024);
  if (mb >= 256) {
    return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  }
  return `${mb.toFixed(1)} MB`;
}

/** Formats a megabyte count into GB (when >= 256 MB) or MB. */
export function formatRamMb(mb: number): string {
  if (mb >= 256) {
    return `${(mb / 1024).toFixed(2)} GB`;
  }
  return `${mb.toFixed(0)} MB`;
}

