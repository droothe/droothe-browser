export type AvailableData = {
  bookmarks: boolean;
  cookies: boolean;
  passwords: boolean;
  history: boolean;
};

export type DetectedBrowser = {
  id: string;
  browserName: string;
  browserKind: string;
  profileName: string;
  profilePath: string;
  userDataPath: string;
  available: AvailableData;
};

export type ImportRequest = {
  profilePath: string;
  userDataPath: string;
  browserName: string;
  browserKind: string;
  profileName: string;
  importBookmarks: boolean;
  importCookies: boolean;
  importPasswords: boolean;
  importHistory: boolean;
};

export type ImportedBookmark = {
  id: string;
  title: string;
  url: string;
  folder: string;
  addedAt: number | null;
};

export type ImportedPassword = {
  id: string;
  originUrl: string;
  username: string;
  password: string;
};

export type ImportedHistoryItem = {
  url: string;
  title: string;
  visitCount: number;
  lastVisitAt: number | null;
};

export type BrowserImportResponse = {
  browserName: string;
  profileName: string;
  bookmarks: ImportedBookmark[];
  passwords: ImportedPassword[];
  history: ImportedHistoryItem[];
  cookiesImported: number;
  cookiesSkipped: number;
  cookiesAppBound: number;
  passwordsAppBound: number;
  warnings: string[];
};

const BOOKMARKS_KEY = "droothe_bookmarks";
const PASSWORDS_KEY = "droothe_passwords";
const HISTORY_KEY = "droothe_history";
const VAULT_RESTORED_KEY = "droothe_vault_restored";

function safeParseArray<T>(raw: string | null): T[] {
  if (!raw) return [];
  try {
    const parsed: unknown = JSON.parse(raw);
    return Array.isArray(parsed) ? (parsed as T[]) : [];
  } catch {
    return [];
  }
}

function readVaultRestored(): Record<string, unknown> {
  try {
    const raw = window.localStorage.getItem(VAULT_RESTORED_KEY);
    if (!raw) return {};
    const parsed: unknown = JSON.parse(raw);
    return parsed && typeof parsed === "object" ? (parsed as Record<string, unknown>) : {};
  } catch {
    return {};
  }
}

export function loadImportedBookmarks(): ImportedBookmark[] {
  const local = safeParseArray<ImportedBookmark>(window.localStorage.getItem(BOOKMARKS_KEY));
  if (local.length > 0) return local;
  const restored = readVaultRestored();
  return Array.isArray(restored.bookmarks) ? (restored.bookmarks as ImportedBookmark[]) : [];
}

export function loadImportedPasswords(): ImportedPassword[] {
  const local = safeParseArray<ImportedPassword>(window.localStorage.getItem(PASSWORDS_KEY));
  if (local.length > 0) return local;
  const restored = readVaultRestored();
  return Array.isArray(restored.passwords) ? (restored.passwords as ImportedPassword[]) : [];
}

export function loadImportedHistory(): ImportedHistoryItem[] {
  return safeParseArray<ImportedHistoryItem>(window.localStorage.getItem(HISTORY_KEY));
}

export function mergeImportedData(result: BrowserImportResponse): {
  bookmarks: ImportedBookmark[];
  passwords: ImportedPassword[];
  history: ImportedHistoryItem[];
} {
  const existingBookmarks = loadImportedBookmarks();
  const bookmarkMap = new Map<string, ImportedBookmark>();
  for (const item of existingBookmarks) {
    bookmarkMap.set(item.url, item);
  }
  for (const item of result.bookmarks) {
    if (!bookmarkMap.has(item.url)) {
      bookmarkMap.set(item.url, item);
    }
  }
  const bookmarks = Array.from(bookmarkMap.values());

  const existingPasswords = loadImportedPasswords();
  const passwordMap = new Map<string, ImportedPassword>();
  for (const item of existingPasswords) {
    passwordMap.set(`${item.originUrl}::${item.username}`, item);
  }
  for (const item of result.passwords) {
    passwordMap.set(`${item.originUrl}::${item.username}`, item);
  }
  const passwords = Array.from(passwordMap.values());

  const existingHistory = loadImportedHistory();
  const historyMap = new Map<string, ImportedHistoryItem>();
  for (const item of [...existingHistory, ...result.history]) {
    const prev = historyMap.get(item.url);
    if (!prev || (item.lastVisitAt ?? 0) > (prev.lastVisitAt ?? 0)) {
      historyMap.set(item.url, item);
    }
  }
  const history = Array.from(historyMap.values())
    .sort((a, b) => (b.lastVisitAt ?? 0) - (a.lastVisitAt ?? 0))
    .slice(0, 500);

  window.localStorage.setItem(BOOKMARKS_KEY, JSON.stringify(bookmarks));
  window.localStorage.setItem(PASSWORDS_KEY, JSON.stringify(passwords));
  window.localStorage.setItem(HISTORY_KEY, JSON.stringify(history));

  const restored = readVaultRestored();
  window.localStorage.setItem(
    VAULT_RESTORED_KEY,
    JSON.stringify({
      ...restored,
      bookmarks,
      passwords,
    }),
  );

  return { bookmarks, passwords, history };
}
