export const NEW_TAB_URL = "droothe://newtab";
export const NEW_TAB_TITLE = "Yeni Sekme";
export type InternalPage =
  | "settings"
  | "downloads"
  | "history"
  | "bookmarks"
  | "help"
  | "task-manager"
  | "profile"
  | "file";
const INTERNAL_PAGE_TITLES: Record<string, string> = {
  "droothe://settings": "Ayarlar",
  "droothe://downloads": "İndirilenler",
  "droothe://history": "Geçmiş",
  "droothe://bookmarks": "Yer İşaretleri",
  "droothe://help": "Klavye Kısayolları",
  "droothe://task-manager": "Görev Yöneticisi",
  "droothe://profile": "Profiller",
  "droothe://file": "Dosya",
};

export function isNewTabUrl(value: string | null | undefined): boolean {
  if (!value?.trim()) return true;
  return value.trim().replace(/\/+$/, "").toLowerCase() === NEW_TAB_URL;
}

export function isInternalBrowserUrl(
  value: string | null | undefined,
): boolean {
  if (!value?.trim()) return false;
  const normalized = value.trim().replace(/\/+$/, "").toLowerCase();
  return (
    isNewTabUrl(normalized) ||
    Object.prototype.hasOwnProperty.call(INTERNAL_PAGE_TITLES, normalized)
  );
}

export function getInternalPage(
  value: string | null | undefined,
): InternalPage | null {
  if (!value?.trim()) return null;
  const normalized = value.trim().replace(/\/+$/, "").toLowerCase();
  return normalized === "droothe://settings"
    ? "settings"
    : normalized === "droothe://downloads"
      ? "downloads"
      : normalized === "droothe://history"
        ? "history"
        : normalized === "droothe://bookmarks"
          ? "bookmarks"
          : normalized === "droothe://help"
            ? "help"
            : normalized === "droothe://task-manager"
              ? "task-manager"
              : normalized === "droothe://profile"
                ? "profile"
                : normalized === "droothe://file"
                  ? "file"
                  : null;
}

export function fallbackTabTitle(url: string): string {
  if (isNewTabUrl(url)) return NEW_TAB_TITLE;
  const internalTitle =
    INTERNAL_PAGE_TITLES[url.trim().replace(/\/+$/, "").toLowerCase()];
  if (internalTitle) return internalTitle;
  try {
    const hostname = new URL(url).hostname.replace(/^www\./i, "");
    if (hostname) return hostname;
  } catch {
    return url
      .replace(/^https?:\/\//i, "")
      .replace(/^www\./i, "")
      .replace(/\/+$/, "");
  }
  return url
    .replace(/^https?:\/\//i, "")
    .replace(/^www\./i, "")
    .replace(/\/+$/, "");
}

export function resolveAddress(input: string): string {
  const value = input.trim();
  if (!value) return NEW_TAB_URL;
  if (isInternalBrowserUrl(value))
    return value.toLowerCase().replace(/\/+$/, "");

  if (/^https?:\/\//i.test(value)) {
    return value;
  }

  if (
    !/\s/.test(value) &&
    (value.includes(".") || value.toLowerCase().startsWith("localhost"))
  ) {
    return `https://${value}`;
  }

  return `https://www.google.com/search?q=${encodeURIComponent(value)}`;
}
