import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { FormEvent, useCallback, useEffect, useRef, useState } from "react";
import ImportBrowserModal from "./components/ImportBrowserModal";
import InternalBrowserPage from "./components/InternalBrowserPage";
import NewTabView from "./components/NewTabView";
import NavigationBar from "./components/NavigationBar";
import ScratchpadDrawer from "./components/ScratchpadDrawer";
import VaultModal from "./components/VaultModal";
import TitleTabBar, { BrowserTab } from "./components/TitleTabBar";
import {
  fallbackTabTitle,
  isNewTabUrl,
  NEW_TAB_TITLE,
  NEW_TAB_URL,
  getInternalPage,
  isInternalBrowserUrl,
  resolveAddress,
} from "./utils/address";

type TabTitleUpdate = { tabId: string; title: string };
type TabNavigationUpdate = { tabId: string; url: string };
type BrowserShortcut = { tabId: string; shortcut: string };
type BrowserLinkEvent = {
  url: string;
  mode: "background" | "foreground" | "window" | "download";
};
type SavedPage = { title: string; url: string };
type OpenedFile = { name: string; url: string };
const SCRATCHPAD_WIDTH = 360;
const DEFAULT_GEMINI_PANEL_WIDTH = 360;
const HISTORY_STORAGE_KEY = "droothe_browser_history";
const BOOKMARKS_STORAGE_KEY = "droothe_browser_bookmarks";
const SETTINGS_URL = "droothe://settings";

function isScratchpadShortcut(event: KeyboardEvent) {
  return (
    (event.key === '"' &&
      !event.altKey &&
      !event.ctrlKey &&
      !event.metaKey) ||
    (event.code === "Backquote" &&
      !event.shiftKey &&
      !event.altKey &&
      !event.ctrlKey &&
      !event.metaKey)
  );
}

function isTypingTarget(event: KeyboardEvent) {
  return event.composedPath().some(
    (target) =>
      target instanceof Element &&
      target.matches('input, textarea, select, [contenteditable="true"]'),
  );
}

type ShortcutActions = {
  tabs: BrowserTab[];
  activeId: string | null;
  createTab: () => Promise<void>;
  closeTab: (tabId: string) => Promise<void>;
  restoreLastTab: () => Promise<void>;
  runHistoryAction: (
    action:
      | "goBack"
      | "goForward"
      | "reload"
      | "hardReload"
      | "stop"
      | "zoomIn"
      | "zoomOut"
      | "zoomReset",
  ) => Promise<void>;
  bookmark: () => void;
  moveTab: (offset: number) => void;
};

function App() {
  const [tabs, setTabs] = useState<BrowserTab[]>([]);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [address, setAddress] = useState("");
  const [error, setError] = useState("");
  const [loadingByTab, setLoadingByTab] = useState<Record<string, boolean>>({});
  const [isScratchpadOpen, setIsScratchpadOpen] = useState(false);
  const [isScratchpadMounted, setIsScratchpadMounted] = useState(false);
  const [isGeminiPanelOpen, setIsGeminiPanelOpen] = useState(false);
  const [geminiPanelWidth, setGeminiPanelWidth] = useState(
    DEFAULT_GEMINI_PANEL_WIDTH,
  );
  const [isVaultOpen, setIsVaultOpen] = useState(false);
  const [isImportOpen, setIsImportOpen] = useState(false);
  const [historyPages, setHistoryPages] = useState<SavedPage[]>([]);
  const [bookmarks, setBookmarks] = useState<SavedPage[]>([]);
  const [storageReady, setStorageReady] = useState(false);
  const [isBookmarksOpen, setIsBookmarksOpen] = useState(false);
  const [notice, setNotice] = useState("");
  const [isPrivateMode, setIsPrivateMode] = useState(false);
  const [isBookmarksBarVisible, setIsBookmarksBarVisible] = useState(false);
  const [isTabSearchOpen, setIsTabSearchOpen] = useState(false);
  const [tabSearch, setTabSearch] = useState("");
  const [isTabSelectionMode, setIsTabSelectionMode] = useState(false);
  const [selectedTabIds, setSelectedTabIds] = useState<Set<string>>(
    () => new Set(),
  );
  const [isBrowserMenuOpen, setIsBrowserMenuOpen] = useState(false);
  const [openedFiles, setOpenedFiles] = useState<Record<string, OpenedFile>>(
    {},
  );
  const nextId = useRef(1);
  const tabsRef = useRef(tabs);
  tabsRef.current = tabs;
  const activeIdRef = useRef(activeId);
  activeIdRef.current = activeId;
  const viewportRef = useRef<HTMLDivElement>(null);
  const addressInputRef = useRef<HTMLInputElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const shortcutSequenceRef = useRef<"file" | "window" | null>(null);
  const openedFilesRef = useRef(openedFiles);
  openedFilesRef.current = openedFiles;
  const closedTabs = useRef<BrowserTab[]>([]);
  const shortcutActionsRef = useRef<ShortcutActions | null>(null);
  const boundsSyncQueue = useRef<Promise<void>>(Promise.resolve());
  const internalNavigationHistory = useRef<Record<string, string[]>>({});
  const privateModeRef = useRef(false);
  privateModeRef.current = isPrivateMode;

  const activeTab = tabs.find((tab) => tab.id === activeId);
  const activeIsNewTab = Boolean(activeTab && isNewTabUrl(activeTab.url));
  const activeInternalPage = activeTab ? getInternalPage(activeTab.url) : null;
  const activeLoading = activeId ? Boolean(loadingByTab[activeId]) : false;
  const matchingTabs = tabs.filter((tab) =>
    `${tab.title} ${tab.url}`
      .toLocaleLowerCase()
      .includes(tabSearch.toLocaleLowerCase()),
  );
  const isRightPanelOpen = isBookmarksOpen;
  const geminiPanelOpen = isGeminiPanelOpen && !isVaultOpen && !isImportOpen;

  const handleError = useCallback((message: string) => setError(message), []);

  useEffect(() => {
    let cancelled = false;
    const parsePages = (value: string | null): SavedPage[] => {
      if (!value) return [];
      const parsed: unknown = JSON.parse(value);
      if (
        !Array.isArray(parsed) ||
        !parsed.every(
          (page) =>
            page &&
            typeof page.title === "string" &&
            typeof page.url === "string",
        )
      ) {
        throw new Error("Saved browser pages have an invalid format.");
      }
      return parsed;
    };
    void invoke<boolean>("is_private_mode")
      .then((privateMode) => {
        if (cancelled) return;
        setIsPrivateMode(privateMode);
        try {
          setHistoryPages(
            privateMode
              ? []
              : parsePages(window.localStorage.getItem(HISTORY_STORAGE_KEY)),
          );
          setBookmarks(
            parsePages(window.localStorage.getItem(BOOKMARKS_STORAGE_KEY)),
          );
        } catch (reason) {
          setError(
            `Could not load browser history or bookmarks: ${String(reason)}`,
          );
        } finally {
          setStorageReady(true);
        }
      })
      .catch((reason) => {
        if (!cancelled) {
          setError(
            `Could not determine private browsing mode: ${String(reason)}`,
          );
          setStorageReady(true);
        }
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    void listen<BrowserLinkEvent>("browser-link", (event) => {
      const { url, mode } = event.payload;
      if (mode === "window") {
        void invoke("new_browser_window").catch((reason) =>
          setError(String(reason)),
        );
        return;
      }
      const tab: BrowserTab = {
        id: String(nextId.current++),
        title: fallbackTabTitle(url),
        url,
      };
      setTabs((current) => [...current, tab]);
      void activateTab(tab).catch((reason) => setError(String(reason)));
    })
      .then((stopListening) => {
        if (cancelled) stopListening();
        else unlisten = stopListening;
      })
      .catch((reason) => setError(String(reason)));
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    if (!storageReady) return;
    try {
      if (!isPrivateMode) {
        window.localStorage.setItem(
          HISTORY_STORAGE_KEY,
          JSON.stringify(historyPages),
        );
      }
      window.localStorage.setItem(
        BOOKMARKS_STORAGE_KEY,
        JSON.stringify(bookmarks),
      );
    } catch (reason) {
      setError(
        `Could not save browser history or bookmarks: ${String(reason)}`,
      );
    }
  }, [historyPages, bookmarks, storageReady, isPrivateMode]);

  useEffect(
    () => () => {
      Object.values(openedFilesRef.current).forEach(({ url }) =>
        URL.revokeObjectURL(url),
      );
    },
    [],
  );

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    void listen<number>("gemini-panel-width-updated", (event) => {
      setGeminiPanelWidth(event.payload);
    })
      .then((stopListening) => {
        if (cancelled) stopListening();
        else unlisten = stopListening;
      })
      .catch((reason) => setError(String(reason)));
    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    if (isScratchpadOpen) {
      setIsScratchpadMounted(true);
      return;
    }
    const timer = window.setTimeout(() => setIsScratchpadMounted(false), 220);
    return () => window.clearTimeout(timer);
  }, [isScratchpadOpen]);

  async function activateTab(tab: BrowserTab) {
    setError("");
    setActiveId(tab.id);
    setAddress(isNewTabUrl(tab.url) ? "" : tab.url);
    await invoke("open_tab", { tabId: tab.id, url: tab.url });
  }

  async function createTab(initialUrl = NEW_TAB_URL) {
    const tab: BrowserTab = {
      id: String(nextId.current++),
      title: isNewTabUrl(initialUrl)
        ? NEW_TAB_TITLE
        : fallbackTabTitle(initialUrl),
      url: initialUrl,
    };
    setTabs((current) => [...current, tab]);
    try {
      await activateTab(tab);
    } catch (reason) {
      setError(String(reason));
    }
  }

  async function openSettingsTab() {
    const existing = tabsRef.current.find((tab) => tab.url === SETTINGS_URL);
    if (existing) {
      try {
        await activateTab(existing);
      } catch (reason) {
        setError(String(reason));
      }
      return;
    }
    await createTab(SETTINGS_URL);
  }

  async function openFile(file: File) {
    const tab: BrowserTab = {
      id: String(nextId.current++),
      title: file.name,
      url: "droothe://file",
    };
    const url = URL.createObjectURL(file);
    setOpenedFiles((current) => ({
      ...current,
      [tab.id]: { name: file.name, url },
    }));
    setTabs((current) => [...current, tab]);
    try {
      await activateTab(tab);
    } catch (reason) {
      URL.revokeObjectURL(url);
      setOpenedFiles((current) => {
        const next = { ...current };
        delete next[tab.id];
        return next;
      });
      setError(String(reason));
    }
  }

  async function closeTab(tabId: string) {
    const index = tabs.findIndex((tab) => tab.id === tabId);
    const closedTab = tabs[index];
    const remaining = tabs.filter((tab) => tab.id !== tabId);
    setTabs(remaining);
    delete internalNavigationHistory.current[tabId];
    const openedFile = openedFiles[tabId];
    if (openedFile) {
      URL.revokeObjectURL(openedFile.url);
      setOpenedFiles((current) => {
        const next = { ...current };
        delete next[tabId];
        return next;
      });
    }

    try {
      await invoke("close_tab", { tabId });
      if (closedTab) {
        closedTabs.current = [...closedTabs.current.slice(-19), closedTab];
      }
      if (activeId === tabId) {
        const nextTab = remaining[Math.max(0, index - 1)];
        if (nextTab) {
          await activateTab(nextTab);
        } else {
          setActiveId(null);
          setAddress("");
          await createTab();
        }
      }
    } catch (reason) {
      setError(String(reason));
    }
  }

  async function restoreLastTab() {
    const previousTab = closedTabs.current.pop();
    if (!previousTab) return;

    const restoredTab = { ...previousTab, id: String(nextId.current++) };
    setTabs((current) => [...current, restoredTab]);
    try {
      await activateTab(restoredTab);
    } catch (reason) {
      setError(String(reason));
    }
  }

  async function navigateTo(target: string, rememberInternalHistory = true) {
    if (!activeId) return;

    const url = isNewTabUrl(target) ? NEW_TAB_URL : target;
    const isInternal = isInternalBrowserUrl(url);
    const currentTab = tabs.find((tab) => tab.id === activeId);
    if (
      rememberInternalHistory &&
      isInternal &&
      currentTab &&
      currentTab.url !== url
    ) {
      const history = internalNavigationHistory.current[activeId] ?? [];
      internalNavigationHistory.current[activeId] = [
        ...history,
        currentTab.url,
      ].slice(-50);
    }
    setAddress(isNewTabUrl(url) ? "" : url);
    setTabs((current) =>
      current.map((tab) =>
        tab.id === activeId
          ? { ...tab, url, title: fallbackTabTitle(url) }
          : tab,
      ),
    );
    if (!isInternal && !privateModeRef.current) {
      if (!privateModeRef.current) {
        const page = { title: fallbackTabTitle(url), url };
        setHistoryPages((current) =>
          [page, ...current.filter((item) => item.url !== url)].slice(0, 200),
        );
      }
    }
    setError("");
    try {
      await invoke(isInternal ? "open_tab" : "navigate_tab", {
        tabId: activeId,
        url,
      });
    } catch (reason) {
      setError(String(reason));
    }
  }

  async function navigate(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    await navigateTo(resolveAddress(address));
  }

  async function runHistoryAction(
    action:
      | "goBack"
      | "goForward"
      | "reload"
      | "hardReload"
      | "stop"
      | "zoomIn"
      | "zoomOut"
      | "zoomReset",
  ) {
    if (!activeId) return;
    if (
      action === "goBack" &&
      activeTab &&
      isInternalBrowserUrl(activeTab.url)
    ) {
      const history = internalNavigationHistory.current[activeId] ?? [];
      const previousUrl = history.pop() ?? NEW_TAB_URL;
      internalNavigationHistory.current[activeId] = history;
      await navigateTo(previousUrl, false);
      return;
    }
    try {
      await invoke("history_tab", { tabId: activeId, action });
      if (action === "stop") {
        setLoadingByTab((current) => ({ ...current, [activeId]: false }));
      }
      setError("");
    } catch (reason) {
      setError(String(reason));
    }
  }

  function bookmarkCurrentPage() {
    if (!activeTab || isInternalBrowserUrl(activeTab.url)) return;
    setIsGeminiPanelOpen(false);
    setIsScratchpadOpen(false);
    setIsBookmarksOpen(true);
    setBookmarks((current) => {
      if (current.some((page) => page.url === activeTab.url)) return current;
      return [{ title: activeTab.title, url: activeTab.url }, ...current];
    });
    setNotice(`Bookmarked: ${activeTab.title}`);
    window.setTimeout(() => setNotice(""), 2200);
  }

  shortcutActionsRef.current = {
    tabs,
    activeId,
    createTab,
    closeTab,
    restoreLastTab,
    runHistoryAction,
    bookmark: bookmarkCurrentPage,
    moveTab: (offset) => {
      if (!activeId) return;
      setTabs((current) => {
        const index = current.findIndex((tab) => tab.id === activeId);
        const nextIndex = index + offset;
        if (index < 0 || nextIndex < 0 || nextIndex >= current.length)
          return current;
        const next = [...current];
        const [tab] = next.splice(index, 1);
        next.splice(nextIndex, 0, tab);
        return next;
      });
    },
  };

  useEffect(() => {
    function runShortcut(shortcut: string, sourceTabId?: string) {
      const actions = shortcutActionsRef.current;
      if (!actions || (sourceTabId && sourceTabId !== actions.activeId)) return;

      switch (shortcut) {
        case "new-tab":
          void actions.createTab().then(() => {
            addressInputRef.current?.focus();
            addressInputRef.current?.select();
          });
          break;
        case "close-tab":
          if (actions.activeId) void actions.closeTab(actions.activeId);
          break;
        case "restore-tab":
          void actions.restoreLastTab();
          break;
        case "reload":
        case "hard-reload":
          if (actions.activeId) {
            const active = actions.tabs.find(
              (tab) => tab.id === actions.activeId,
            );
            if (active && !isNewTabUrl(active.url)) {
              void actions.runHistoryAction(
                shortcut === "hard-reload" ? "hardReload" : "reload",
              );
            }
          }
          break;
        case "back":
        case "forward":
          if (actions.activeId) {
            void actions.runHistoryAction(
              shortcut === "back" ? "goBack" : "goForward",
            );
          }
          break;
        case "zoom-in":
        case "zoom-out":
        case "zoom-reset":
          if (actions.activeId) {
            const action =
              shortcut === "zoom-in"
                ? "zoomIn"
                : shortcut === "zoom-out"
                  ? "zoomOut"
                  : "zoomReset";
            void actions.runHistoryAction(action);
          }
          break;
        case "new-window":
          void invoke("new_browser_window").catch((reason) =>
            setError(String(reason)),
          );
          break;
        case "new-private-window":
        case "guest-window":
          void invoke("new_private_browser_window").catch((reason) =>
            setError(String(reason)),
          );
          break;
        case "close-window":
          void invoke("win_close").catch((reason) => setError(String(reason)));
          break;
        case "minimize-window":
          void invoke("win_minimize").catch((reason) =>
            setError(String(reason)),
          );
          break;
        case "maximize-window":
          void invoke("win_toggle_maximize").catch((reason) =>
            setError(String(reason)),
          );
          break;
        case "history":
          setIsGeminiPanelOpen(false);
          setIsScratchpadOpen(false);
          setIsBookmarksOpen(false);
          void navigateTo("droothe://history");
          break;
        case "downloads":
          setIsGeminiPanelOpen(false);
          setIsScratchpadOpen(false);
          setIsBookmarksOpen(false);
          void navigateTo("droothe://downloads");
          break;
        case "settings":
          setIsGeminiPanelOpen(false);
          setIsScratchpadOpen(false);
          setIsBookmarksOpen(false);
          void openSettingsTab();
          break;
        case "bookmark":
          actions.bookmark();
          break;
        case "find":
          if (actions.activeId) {
            void invoke("open_find_bar", { tabId: actions.activeId }).catch(
              (reason) => setError(String(reason)),
            );
          }
          break;
        case "find-next":
        case "find-previous":
          if (actions.activeId) {
            void invoke("history_tab", {
              tabId: actions.activeId,
              action: shortcut === "find-next" ? "findNext" : "findPrevious",
            }).catch((reason) => setError(String(reason)));
          }
          break;
        case "open-file":
          fileInputRef.current?.click();
          break;
        case "view-source":
          if (actions.activeId) {
            void invoke("history_tab", {
              tabId: actions.activeId,
              action: "viewSource",
            }).catch((reason) => setError(String(reason)));
          }
          break;
        case "complete-domain": {
          const value = addressInputRef.current?.value.trim() ?? "";
          if (!value) break;
          const url =
            !/\s/.test(value) && !value.includes(".")
              ? `https://www.${value}.com`
              : resolveAddress(value);
          void navigateTo(url);
          break;
        }
        case "open-address-new-tab": {
          const url = resolveAddress(addressInputRef.current?.value ?? "");
          const tab: BrowserTab = {
            id: String(nextId.current++),
            title: fallbackTabTitle(url),
            url,
          };
          setTabs((current) => [...current, tab]);
          void activateTab(tab).catch((reason) => setError(String(reason)));
          break;
        }
        case "print":
        case "save-page":
        case "toggle-caret-browsing":
          if (actions.activeId) {
            const action =
              shortcut === "print"
                ? "print"
                : shortcut === "save-page"
                  ? "savePage"
                  : "toggleCaretBrowsing";
            void invoke("history_tab", {
              tabId: actions.activeId,
              action,
            }).catch((reason) => setError(String(reason)));
          }
          break;
        case "bookmarks-bar":
          setIsBookmarksBarVisible((visible) => !visible);
          break;
        case "bookmarks-manager":
          void navigateTo("droothe://bookmarks");
          break;
        case "tab-search":
          setIsTabSearchOpen(true);
          setIsTabSelectionMode(false);
          setTabSearch("");
          break;
        case "select-tabs":
          setIsTabSearchOpen(true);
          setIsTabSelectionMode(true);
          setSelectedTabIds(new Set());
          setTabSearch("");
          break;
        case "move-tab-left":
          actions.moveTab(-1);
          break;
        case "move-tab-right":
          actions.moveTab(1);
          break;
        case "clear-data":
          setHistoryPages([]);
          setNotice("Tarama geçmişi temizlendi.");
          window.setTimeout(() => setNotice(""), 2200);
          break;
        case "home":
          void navigateTo(NEW_TAB_URL);
          break;
        case "open-menu":
          setIsBrowserMenuOpen((open) => !open);
          break;
        case "task-manager":
          void navigateTo("droothe://task-manager");
          break;
        case "help":
          void navigateTo("droothe://help");
          break;
        case "profile":
          void navigateTo("droothe://profile");
          break;
        case "split-view":
          setNotice("Bölünmüş görünüm henüz kullanılabilir değil.");
          window.setTimeout(() => setNotice(""), 2200);
          break;
        case "focus-inactive-dialog":
          document
            .querySelector<HTMLElement>('[role="dialog"] button')
            ?.focus();
          break;
        case "open-window-menu":
          break;
        case "focus-first-toolbar":
          document.querySelector<HTMLElement>('[aria-label="Back"]')?.focus();
          break;
        case "focus-last-toolbar":
          document
            .querySelector<HTMLElement>('[aria-label="Settings"]')
            ?.focus();
          break;
        case "focus-web-content":
          if (actions.activeId) {
            void invoke("focus_active_webview").catch((reason) =>
              setError(String(reason)),
            );
          }
          break;
        case "escape": {
          setIsTabSearchOpen(false);
          setIsBrowserMenuOpen(false);
          setIsBookmarksOpen(false);
          const activeId = actions.activeId;
          if (activeId) {
            void invoke("escape_page_action", { tabId: activeId })
              .then(() =>
                setLoadingByTab((current) => ({
                  ...current,
                  [activeId]: false,
                })),
              )
              .catch((reason) => setError(String(reason)));
          }
          break;
        }
        case "fullscreen":
          void invoke("toggle_fullscreen").catch((reason) =>
            setError(String(reason)),
          );
          break;
        case "devtools":
          void invoke("toggle_devtools").catch((reason) =>
            setError(String(reason)),
          );
          break;
        case "focus-address":
          addressInputRef.current?.focus();
          addressInputRef.current?.select();
          break;
        case "toggle-scratchpad":
          setIsScratchpadOpen((open) => !open);
          break;
        case "toggle-gemini-panel":
          setIsBookmarksOpen(false);
          setIsGeminiPanelOpen((open) => !open);
          break;
        case "next-tab":
        case "previous-tab": {
          if (!actions.activeId || actions.tabs.length < 2) break;
          const currentIndex = actions.tabs.findIndex(
            (tab) => tab.id === actions.activeId,
          );
          const offset = shortcut === "next-tab" ? 1 : -1;
          const nextIndex =
            (currentIndex + offset + actions.tabs.length) % actions.tabs.length;
          const nextTab = actions.tabs[nextIndex];
          if (nextTab)
            void activateTab(nextTab).catch((reason) =>
              setError(String(reason)),
            );
          break;
        }
        default: {
          const tabIndex = shortcut.startsWith("tab-")
            ? Number(shortcut.slice(4))
            : 0;
          if (tabIndex < 1 || tabIndex > 9 || actions.tabs.length === 0) break;
          const tab =
            actions.tabs[
              tabIndex === 9 ? actions.tabs.length - 1 : tabIndex - 1
            ];
          if (tab)
            void activateTab(tab).catch((reason) => setError(String(reason)));
        }
      }
    }

    function onKeyDown(event: KeyboardEvent) {
      const key = event.key.toLowerCase();
      const modifier = event.ctrlKey || event.metaKey;
      let shortcut: string | undefined;

      const sequence = shortcutSequenceRef.current;
      if (sequence === "file" && key === "x") shortcut = "close-window";
      else if (sequence === "window" && key === "n")
        shortcut = "minimize-window";
      else if (sequence === "window" && key === "x")
        shortcut = "maximize-window";
      if (sequence) shortcutSequenceRef.current = null;

      if (!shortcut && modifier && event.shiftKey && key === "t")
        shortcut = "restore-tab";
      else if (!shortcut && modifier && event.shiftKey && key === "n")
        shortcut = "new-private-window";
      else if (!shortcut && modifier && event.shiftKey && key === "a")
        shortcut = "tab-search";
      else if (!shortcut && modifier && event.shiftKey && key === "b")
        shortcut = "bookmarks-bar";
      else if (!shortcut && modifier && event.shiftKey && key === "o")
        shortcut = "bookmarks-manager";
      else if (!shortcut && modifier && event.shiftKey && key === "w")
        shortcut = "close-window";
      else if (!shortcut && modifier && event.shiftKey && key === "m")
        shortcut = "guest-window";
      else if (!shortcut && modifier && event.shiftKey && key === "h")
        shortcut = "select-tabs";
      else if (!shortcut && modifier && event.shiftKey && key === "delete")
        shortcut = "clear-data";
      else if (!shortcut && modifier && event.shiftKey && key === "pageup")
        shortcut = "move-tab-left";
      else if (!shortcut && modifier && event.shiftKey && key === "pagedown")
        shortcut = "move-tab-right";
      else if (
        !shortcut &&
        modifier &&
        event.shiftKey &&
        (key === "i" || key === "j")
      )
        shortcut = "devtools";
      else if (!shortcut && modifier && event.shiftKey && key === "r")
        shortcut = "hard-reload";
      else if (
        !shortcut &&
        event.altKey &&
        !modifier &&
        !event.shiftKey &&
        key === "g"
      )
        shortcut = "toggle-gemini-panel";
      else if (!shortcut && modifier && !event.shiftKey && key === "t")
        shortcut = "new-tab";
      else if (
        !shortcut &&
        modifier &&
        !event.shiftKey &&
        (key === "w" || key === "f4")
      )
        shortcut = "close-tab";
      else if (!shortcut && modifier && !event.shiftKey && key === "n")
        shortcut = "new-window";
      else if (!shortcut && modifier && !event.shiftKey && key === "h")
        shortcut = "history";
      else if (!shortcut && modifier && !event.shiftKey && key === "j")
        shortcut = "downloads";
      else if (!shortcut && modifier && !event.shiftKey && key === ",")
        shortcut = "settings";
      else if (!shortcut && modifier && !event.shiftKey && key === "d")
        shortcut = "bookmark";
      else if (!shortcut && modifier && !event.shiftKey && key === "f")
        shortcut = "find";
      else if (
        !shortcut &&
        modifier &&
        !event.shiftKey &&
        (key === "k" || key === "e" || key === "l")
      )
        shortcut = "focus-address";
      else if (!shortcut && modifier && !event.shiftKey && key === "enter")
        shortcut = "complete-domain";
      else if (!shortcut && modifier && !event.shiftKey && key === "p")
        shortcut = "print";
      else if (!shortcut && modifier && !event.shiftKey && key === "s")
        shortcut = "save-page";
      else if (!shortcut && modifier && !event.shiftKey && key === "o")
        shortcut = "open-file";
      else if (!shortcut && modifier && !event.shiftKey && key === "u")
        shortcut = "view-source";
      else if (!shortcut && modifier && key === "g")
        shortcut = event.shiftKey ? "find-previous" : "find-next";
      else if (!shortcut && modifier && (key === "+" || key === "="))
        shortcut = "zoom-in";
      else if (!shortcut && modifier && !event.shiftKey && key === "-")
        shortcut = "zoom-out";
      else if (!shortcut && modifier && !event.shiftKey && key === "0")
        shortcut = "zoom-reset";
      else if (!shortcut && event.key === "F12") shortcut = "devtools";
      else if (!shortcut && event.key === "F11") shortcut = "fullscreen";
      else if (!shortcut && event.key === "F1") shortcut = "help";
      else if (!shortcut && event.key === "F7")
        shortcut = "toggle-caret-browsing";
      else if (!shortcut && event.key === "F10")
        shortcut = "focus-last-toolbar";
      else if (!shortcut && event.shiftKey && event.altKey && key === "t")
        shortcut = "focus-first-toolbar";
      else if (!shortcut && event.shiftKey && event.altKey && key === "a")
        shortcut = "focus-inactive-dialog";
      else if (!shortcut && event.shiftKey && event.altKey && key === "n")
        shortcut = "split-view";
      else if (!shortcut && event.shiftKey && key === "escape")
        shortcut = "task-manager";
      else if (!shortcut && event.ctrlKey && event.key === "F6")
        shortcut = "focus-web-content";
      else if (!shortcut && event.key === "F5" && !modifier)
        shortcut = "reload";
      else if (!shortcut && modifier && !event.shiftKey && key === "r")
        shortcut = "reload";
      else if (!shortcut && event.key === "F6" && !modifier)
        shortcut = "focus-address";
      else if (
        !shortcut &&
        event.altKey &&
        !modifier &&
        !event.shiftKey &&
        key === "d"
      )
        shortcut = "focus-address";
      else if (
        !shortcut &&
        event.altKey &&
        !modifier &&
        !event.shiftKey &&
        key === "home"
      )
        shortcut = "home";
      else if (
        !shortcut &&
        event.altKey &&
        !modifier &&
        !event.shiftKey &&
        key === "f4"
      )
        shortcut = "close-window";
      else if (
        !shortcut &&
        event.altKey &&
        !modifier &&
        !event.shiftKey &&
        (key === "f" || key === "e")
      ) {
        shortcut = "open-menu";
        shortcutSequenceRef.current = "file";
      } else if (
        !shortcut &&
        event.altKey &&
        !modifier &&
        !event.shiftKey &&
        key === "enter"
      )
        shortcut = "open-address-new-tab";
      else if (
        !shortcut &&
        event.altKey &&
        !modifier &&
        !event.shiftKey &&
        key === " "
      ) {
        shortcut = "open-window-menu";
        shortcutSequenceRef.current = "window";
      } else if (
        !shortcut &&
        isScratchpadShortcut(event) &&
        !isTypingTarget(event)
      )
        shortcut = "toggle-scratchpad";
      else if (!shortcut && modifier && key === "tab")
        shortcut = event.shiftKey ? "previous-tab" : "next-tab";
      else if (!shortcut && modifier && !event.shiftKey && key === "pagedown")
        shortcut = "next-tab";
      else if (!shortcut && modifier && !event.shiftKey && key === "pageup")
        shortcut = "previous-tab";
      else if (
        !shortcut &&
        modifier &&
        !event.shiftKey &&
        /^[1-9]$/.test(event.key)
      )
        shortcut = `tab-${event.key}`;
      else if (!shortcut && event.altKey && !modifier && key === "arrowleft")
        shortcut = "back";
      else if (!shortcut && event.altKey && !modifier && key === "arrowright")
        shortcut = "forward";
      else if (
        !shortcut &&
        !modifier &&
        !event.altKey &&
        key === "backspace" &&
        !(
          event.target instanceof Element &&
          event.target.closest(
            'input, textarea, select, [contenteditable="true"]',
          )
        )
      ) {
        shortcut = "back";
      } else if (!shortcut && event.key === "Escape") shortcut = "escape";

      if (!shortcut) return;
      event.preventDefault();
      event.stopPropagation();
      runShortcut(shortcut);
    }

    window.addEventListener("keydown", onKeyDown, true);
    let unlisten: (() => void) | undefined;
    let cancelled = false;
    void listen<BrowserShortcut>("browser-shortcut", (event) => {
      runShortcut(event.payload.shortcut, event.payload.tabId);
    })
      .then((stopListening) => {
        if (cancelled) stopListening();
        else unlisten = stopListening;
      })
      .catch((reason) => setError(String(reason)));

    return () => {
      cancelled = true;
      window.removeEventListener("keydown", onKeyDown, true);
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    let unlistenLoad: (() => void) | undefined;
    let unlistenTitle: (() => void) | undefined;
    let unlistenNavigation: (() => void) | undefined;
    let cancelled = false;

    void (async () => {
      const stopLoadListener = await listen<string>(
        "tab-load-state",
        (event) => {
          const [tabId, loading] = event.payload.split("|");
          if (!tabId) return;
          setLoadingByTab((current) => ({
            ...current,
            [tabId]: loading === "true",
          }));
        },
      );
      if (cancelled) {
        stopLoadListener();
        return;
      }
      unlistenLoad = stopLoadListener;

      const stopTitleListener = await listen<TabTitleUpdate>(
        "tab-title-updated",
        (event) => {
          const { tabId, title } = event.payload;
          setTabs((current) =>
            current.map((tab) =>
              tab.id === tabId
                ? { ...tab, title: title.trim() || fallbackTabTitle(tab.url) }
                : tab,
            ),
          );
        },
      );
      if (cancelled) {
        stopTitleListener();
        return;
      }
      unlistenTitle = stopTitleListener;

      const stopNavigationListener = await listen<TabNavigationUpdate>(
        "tab-navigated",
        (event) => {
          const { tabId, url } = event.payload;
          if (!/^https?:\/\//i.test(url)) return;
          setTabs((current) =>
            current.map((tab) => (tab.id === tabId ? { ...tab, url } : tab)),
          );
          if (activeIdRef.current === tabId) setAddress(url);
          const page = { title: fallbackTabTitle(url), url };
          setHistoryPages((current) =>
            [page, ...current.filter((item) => item.url !== url)].slice(0, 200),
          );
        },
      );
      if (cancelled) {
        stopNavigationListener();
        return;
      }
      unlistenNavigation = stopNavigationListener;
      if (!cancelled) {
        void createTab();
      }
    })().catch((reason) => setError(String(reason)));

    return () => {
      cancelled = true;
      unlistenLoad?.();
      unlistenTitle?.();
      unlistenNavigation?.();
    };
  }, []);

  useEffect(() => {
    const viewport = viewportRef.current;
    if (!viewport || !activeId) return;

    const currentWindow = getCurrentWindow();
    let cancelled = false;
    const syncBounds = () => {
      boundsSyncQueue.current = boundsSyncQueue.current
        .then(async () => {
          if (cancelled) return;
          const rect = viewport.getBoundingClientRect();
          const [innerSize, scaleFactor] = await Promise.all([
            currentWindow.innerSize(),
            currentWindow.scaleFactor(),
          ]);
          if (cancelled) return;
          const viewportWidth =
            rect.width > 0 ? rect.width : innerSize.width / scaleFactor;
          const toolbarHeight = isBookmarksBarVisible ? 112 : 84;
          const height = Math.max(
            1,
            innerSize.height / scaleFactor - toolbarHeight,
          );
          const rightPanelOpen =
            isRightPanelOpen && !isVaultOpen && !isImportOpen;
          const leftOffset = geminiPanelOpen ? geminiPanelWidth : 0;
          const rightOffset =
            (isScratchpadOpen ? SCRATCHPAD_WIDTH : 0) +
            (rightPanelOpen ? DEFAULT_GEMINI_PANEL_WIDTH : 0);
          const width = Math.max(200, viewportWidth - leftOffset - rightOffset);
          await invoke("sync_active_webview_bounds", {
            x: leftOffset,
            y: toolbarHeight,
            width,
            height,
            scratchpadOpen: isScratchpadOpen,
            geminiPanelOpen,
            geminiPanelWidth,
            rightPanelOpen,
            bookmarksBarOpen: isBookmarksBarVisible,
          });
        })
        .catch((reason) => {
          if (!cancelled) setError(String(reason));
        });
    };

    const observer = new ResizeObserver(() => void syncBounds());
    observer.observe(viewport);
    let unlistenResize: (() => void) | undefined;
    void currentWindow
      .onResized(() => void syncBounds())
      .then((stopListening) => {
        if (cancelled) {
          stopListening();
        } else {
          unlistenResize = stopListening;
        }
      })
      .catch((reason) => setError(String(reason)));
    void syncBounds();

    return () => {
      cancelled = true;
      unlistenResize?.();
      observer.disconnect();
    };
  }, [
    activeId,
    isScratchpadOpen,
    isRightPanelOpen,
    geminiPanelOpen,
    geminiPanelWidth,
    isVaultOpen,
    isImportOpen,
    isBookmarksBarVisible,
  ]);

  return (
    <div className="relative flex h-full w-full flex-col overflow-hidden bg-[var(--bg-shell)] text-[var(--text-primary)]">
      <input
        ref={fileInputRef}
        type="file"
        className="hidden"
        onChange={(event) => {
          const file = event.currentTarget.files?.[0];
          if (file) void openFile(file);
          event.currentTarget.value = "";
        }}
      />
      <header
        className="flex w-full shrink-0 flex-col overflow-hidden"
        style={{ height: isBookmarksBarVisible ? 112 : 84 }}
      >
        <TitleTabBar
          tabs={tabs}
          activeId={activeId}
          onActivate={(tab) =>
            void activateTab(tab).catch((reason) => setError(String(reason)))
          }
          onClose={(tabId) => void closeTab(tabId)}
          onCreate={() => void createTab()}
          onReorder={(fromTabId, toTabId) => {
            setTabs((current) => {
              const fromIndex = current.findIndex(
                (tab) => tab.id === fromTabId,
              );
              const toIndex = current.findIndex((tab) => tab.id === toTabId);
              if (fromIndex < 0 || toIndex < 0 || fromIndex === toIndex)
                return current;
              const next = [...current];
              const [moved] = next.splice(fromIndex, 1);
              next.splice(toIndex, 0, moved);
              return next;
            });
          }}
          onError={handleError}
        />
        <NavigationBar
          address={address}
          addressInputRef={addressInputRef}
          activeId={activeId}
          activeUrl={activeTab?.url ?? ""}
          isNewTab={activeIsNewTab}
          loading={activeLoading}
          geminiPanelOpen={geminiPanelOpen}
          error={error}
          onAddressChange={setAddress}
          onSubmit={navigate}
          onHistoryAction={(action) => void runHistoryAction(action)}
          onToggleGeminiPanel={() => {
            setIsBookmarksOpen(false);
            setIsGeminiPanelOpen((open) => !open);
          }}
          onOpenBookmarks={() => {
            setIsGeminiPanelOpen(false);
            setIsScratchpadOpen(false);
            setIsBookmarksOpen(true);
          }}
          onOpenImport={() => setIsImportOpen(true)}
          onOpenSettings={() => {
            setIsGeminiPanelOpen(false);
            setIsScratchpadOpen(false);
            setIsBookmarksOpen(false);
            void openSettingsTab();
          }}
          onError={handleError}
        />
        {isBookmarksBarVisible && (
          <nav
            aria-label="Yer işaretleri çubuğu"
            className="flex h-7 min-h-7 items-center gap-1 overflow-x-auto border-b border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3"
          >
            {bookmarks.map((page) => (
              <button
                key={`${page.url}-${page.title}`}
                type="button"
                onClick={() => void navigateTo(page.url)}
                className="max-w-40 shrink-0 truncate rounded px-2 py-1 text-[11px] text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
                title={page.url}
              >
                {page.title}
              </button>
            ))}
          </nav>
        )}
        {activeTab && <span className="sr-only">{activeTab.title}</span>}
      </header>
      {isBrowserMenuOpen && (
        <div className="absolute right-2 top-10 z-[80] w-56 rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-1.5 shadow-2xl">
          {[
            ["Geçmiş", "droothe://history"],
            ["İndirilenler", "droothe://downloads"],
            ["Yer işaretleri", "droothe://bookmarks"],
            ["Ayarlar", "droothe://settings"],
            ["Kısayol yardımı", "droothe://help"],
          ].map(([label, url]) => (
            <button
              key={url}
              type="button"
              onClick={() => {
                setIsBrowserMenuOpen(false);
                if (url === SETTINGS_URL) void openSettingsTab();
                else void navigateTo(url);
              }}
              className="block w-full rounded-lg px-3 py-2 text-left text-xs hover:bg-[var(--bg-hover)]"
            >
              {label}
            </button>
          ))}
          <button
            type="button"
            onClick={() => {
              setIsBrowserMenuOpen(false);
              void invoke("new_private_browser_window").catch((reason) =>
                setError(String(reason)),
              );
            }}
            className="block w-full rounded-lg px-3 py-2 text-left text-xs hover:bg-[var(--bg-hover)]"
          >
            Gizli pencere aç
          </button>
        </div>
      )}
      {isTabSearchOpen && (
        <div
          className="absolute inset-0 z-[90] flex items-start justify-center bg-black/40 pt-[12vh]"
          onMouseDown={(event) => {
            if (event.target === event.currentTarget) setIsTabSearchOpen(false);
          }}
        >
          <section
            role="dialog"
            aria-modal="true"
            aria-label={
              isTabSelectionMode ? "Sekme seçimi" : "Açık sekmelerde ara"
            }
            className="flex max-h-[70vh] w-full max-w-xl flex-col overflow-hidden rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] shadow-2xl"
          >
            <input
              autoFocus
              value={tabSearch}
              onChange={(event) => setTabSearch(event.target.value)}
              placeholder={
                isTabSelectionMode
                  ? "Sekmeleri filtrele..."
                  : "Açık sekmelerde ara..."
              }
              className="border-b border-[var(--border-subtle)] bg-transparent px-5 py-4 text-sm outline-none"
            />
            <div className="min-h-0 flex-1 overflow-y-auto p-2">
              {matchingTabs.map((tab) => (
                <button
                  key={tab.id}
                  type="button"
                  onClick={() => {
                    if (isTabSelectionMode) {
                      setSelectedTabIds((current) => {
                        const next = new Set(current);
                        if (next.has(tab.id)) next.delete(tab.id);
                        else next.add(tab.id);
                        return next;
                      });
                    } else {
                      setIsTabSearchOpen(false);
                      void activateTab(tab).catch((reason) =>
                        setError(String(reason)),
                      );
                    }
                  }}
                  className="flex w-full items-center gap-3 rounded-lg px-3 py-2 text-left hover:bg-[var(--bg-hover)]"
                >
                  {isTabSelectionMode && (
                    <input
                      type="checkbox"
                      checked={selectedTabIds.has(tab.id)}
                      readOnly
                    />
                  )}
                  <span className="min-w-0 flex-1">
                    <span className="block truncate text-xs font-medium">
                      {tab.title}
                    </span>
                    <span className="block truncate text-[10px] text-[var(--text-muted)]">
                      {tab.url}
                    </span>
                  </span>
                </button>
              ))}
              {matchingTabs.length === 0 && (
                <p className="p-5 text-center text-xs text-[var(--text-muted)]">
                  Eşleşen sekme bulunamadı.
                </p>
              )}
            </div>
            {isTabSelectionMode && (
              <footer className="flex items-center justify-between border-t border-[var(--border-subtle)] px-4 py-3">
                <span className="text-xs text-[var(--text-muted)]">
                  {selectedTabIds.size} sekme seçili
                </span>
                <button
                  type="button"
                  onClick={async () => {
                    for (const tabId of selectedTabIds) await closeTab(tabId);
                    setIsTabSearchOpen(false);
                    setIsTabSelectionMode(false);
                  }}
                  disabled={selectedTabIds.size === 0}
                  className="rounded-lg bg-[var(--accent-primary)] px-3 py-2 text-xs font-medium text-white disabled:opacity-50"
                >
                  Seçilenleri kapat
                </button>
              </footer>
            )}
          </section>
        </div>
      )}
      <div
        ref={viewportRef}
        className="relative min-h-0 flex-1 overflow-hidden"
      >
        {(activeIsNewTab || activeInternalPage) && (
          <div
            className="h-full min-w-0"
            style={{
              boxSizing: "border-box",
              marginLeft: geminiPanelOpen ? geminiPanelWidth : 0,
              width: `max(0px, calc(100% - ${
                (isScratchpadOpen ? SCRATCHPAD_WIDTH : 0) +
                (geminiPanelOpen ? geminiPanelWidth : 0) +
                (isRightPanelOpen && !isVaultOpen && !isImportOpen
                  ? DEFAULT_GEMINI_PANEL_WIDTH
                  : 0)
              }px))`,
            }}
          >
            {activeIsNewTab ? (
              <NewTabView
                onNavigate={(url) => void navigateTo(url)}
                onError={handleError}
              />
            ) : activeInternalPage ? (
              <InternalBrowserPage
                page={activeInternalPage}
                history={historyPages}
                bookmarks={bookmarks}
                tabs={tabs}
                fileUrl={activeId ? openedFiles[activeId]?.url : undefined}
                fileName={activeId ? openedFiles[activeId]?.name : undefined}
                onNavigate={(url) => void navigateTo(url)}
                onClearHistory={() => setHistoryPages([])}
                onOpenVault={() => setIsVaultOpen(true)}
                onOpenImport={() => setIsImportOpen(true)}
                onOpenDownloads={() =>
                  void invoke("open_downloads").catch((reason) =>
                    setError(String(reason)),
                  )
                }
                onToggleScratchpad={() => setIsScratchpadOpen((open) => !open)}
                onCloseTab={(tabId) => void closeTab(tabId)}
                onOpenPrivateWindow={() =>
                  void invoke("new_private_browser_window").catch((reason) =>
                    setError(String(reason)),
                  )
                }
              />
            ) : null}
          </div>
        )}
      </div>
      {isScratchpadMounted && (
        <ScratchpadDrawer
          open={isScratchpadOpen}
          rightOffset={
            isRightPanelOpen && !isVaultOpen && !isImportOpen
              ? DEFAULT_GEMINI_PANEL_WIDTH
              : 0
          }
          currentPage={
            activeTab ? { title: activeTab.title, url: activeTab.url } : null
          }
          onClose={() => setIsScratchpadOpen(false)}
          onError={handleError}
        />
      )}
      <VaultModal
        open={isVaultOpen}
        onClose={() => setIsVaultOpen(false)}
        onOpenImport={() => setIsImportOpen(true)}
        onError={handleError}
      />
      <ImportBrowserModal
        open={isImportOpen}
        onClose={() => setIsImportOpen(false)}
        onNavigate={(url) => void navigateTo(url)}
        onError={handleError}
      />
      {isBookmarksOpen && (
        <aside
          aria-label="Bookmarks"
          className="absolute bottom-0 right-0 top-[84px] z-30 flex w-[360px] flex-col border-l border-[var(--border-subtle)] bg-[var(--bg-surface)] shadow-2xl"
        >
          <header className="flex h-11 shrink-0 items-center justify-between border-b border-[var(--border-subtle)] px-3">
            <h2 className="text-sm font-semibold">Yer İmleri</h2>
            <button
              type="button"
              aria-label="Close saved pages"
              onClick={() => setIsBookmarksOpen(false)}
              className="rounded px-2 py-1 text-[var(--text-secondary)] hover:bg-[var(--bg-hover)]"
            >
              ×
            </button>
          </header>
          <div className="min-h-0 flex-1 overflow-y-auto p-2">
            {bookmarks.length === 0 ? (
              <p className="p-5 text-center text-xs text-[var(--text-muted)]">
                Henüz yer imi yok.
              </p>
            ) : (
              bookmarks.map((page) => (
                <button
                  key={`${page.url}-${page.title}`}
                  type="button"
                  onClick={() => {
                    setIsBookmarksOpen(false);
                    void navigateTo(page.url);
                  }}
                  className="flex w-full flex-col items-start gap-1 rounded-lg px-3 py-2 text-left hover:bg-[var(--bg-hover)]"
                >
                  <span className="w-full truncate text-xs font-medium text-[var(--text-primary)]">
                    {page.title}
                  </span>
                  <span className="w-full truncate text-[10px] text-[var(--text-muted)]">
                    {page.url}
                  </span>
                </button>
              ))
            )}
          </div>
        </aside>
      )}
      {notice && (
        <div
          role="status"
          className="absolute bottom-4 left-1/2 z-[70] -translate-x-1/2 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3 py-2 text-xs shadow-lg"
        >
          {notice}
        </div>
      )}
    </div>
  );
}

export default App;
