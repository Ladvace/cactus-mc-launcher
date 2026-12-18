import { convertFileSrc } from "@tauri-apps/api/core";

const PREFIX = "instance-icon:";

export function instanceIconSrc(icon: string | null | undefined): string | undefined {
  if (!icon) return undefined;
  if (!icon.startsWith(PREFIX)) return icon;
  return convertFileSrc(icon.slice(PREFIX.length), "instance-icon");
}
