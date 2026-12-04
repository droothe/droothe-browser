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
type SavedPage = { title: string; url: string };
const SCRATCHPAD_WIDTH = 360;
const DEFAULT_GEMINI_PANEL_WIDTH = 360;
const HISTORY_STORAGE_KEY = "droothe_browser_history";
const BOOKMARKS_STORAGE_KEY = "droothe_browser_bookmarks";
type ShortcutActions = {
  tabs: BrowserTab[];
  activeId: string | null;
  createTab: () => Promise<void>;
  closeTab: (tabId: string) => Promise<void>;
  restoreLastTab: () => Promise<void>;
  runHistoryAction: (
    action: "goBack" | "goForward" | "reload" | "hardReload" | "stop" | "zoomIn" | "zoomOut" | "zoomReset",
  ) => Promise<void>;
  bookmark: () => void;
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
  const [geminiPanelWidth, setGeminiPanelWidth] = useState(DEFAULT_GEMINI_PANEL_WIDTH);
  const [isVaultOpen, setIsVaultOpen] = useState(false);
  const [isImportOpen, setIsImportOpen] = useState(false);
  const [historyPages, setHistoryPages] = useState<SavedPage[]>([]);
  const [bookmarks, setBookmarks] = useState<SavedPage[]>([]);
  const [storageReady, setStorageReady] = useState(false);
  const [isBookmarksOpen, setIsBookmarksOpen] = useState(false);
  const [notice, setNotice] = useState("");
  const nextId = useRef(1);
  const activeIdRef = useRef(activeId);
  activeIdRef.current = activeId;
  const viewportRef = useRef<HTMLDivElement>(null);
  const addressInputRef = useRef<HTMLInputElement>(null);
  const closedTabs = useRef<BrowserTab[]>([]);
  const shortcutActionsRef = useRef<ShortcutActions | null>(null);
  const boundsSyncQueue = useRef<Promise<void>>(Promise.resolve());
  const internalNavigationHistory = useRef<Record<string, string[]>>({});

  const activeTab = tabs.find((tab) => tab.id === activeId);
  const activeIsNewTab = Boolean(activeTab && isNewTabUrl(activeTab.url));
  const activeInternalPage = activeTab ? getInternalPage(activeTab.url) : null;
  const activeLoading = activeId ? Boolean(loadingByTab[activeId]) : false;
  const isRightPanelOpen = isBookmarksOpen;
  const geminiPanelOpen = isGeminiPanelOpen && !isVaultOpen && !isImportOpen;

  const handleError = useCallback((message: string) => setError(message), []);

  useEffect(() => {
    try {
      const history = window.localStorage.getItem(HISTORY_STORAGE_KEY);
      const savedBookmarks = window.localStorage.getItem(BOOKMARKS_STORAGE_KEY);
      const parsePages = (value: string | null): SavedPage[] => {
        if (!value) return [];
        const parsed: unknown = JSON.parse(value);
        if (
          !Array.isArray(parsed) ||
          !parsed.every((page) => page && typeof page.title === "string" && typeof page.url === "string")
        ) {
          throw new Error("Saved browser pages have an invalid format.");
        }
        return parsed;
      };
      setHistoryPages(parsePages(history));
      setBookmarks(parsePages(savedBookmarks));
    } catch (reason) {
      setError(`Could not load browser history or bookmarks: ${String(reason)}`);
    } finally {
      setStorageReady(true);
    }
  }, []);

  useEffect(() => {
    if (!storageReady) return;
    try {
      window.localStorage.setItem(HISTORY_STORAGE_KEY, JSON.stringify(historyPages));
      window.localStorage.setItem(BOOKMARKS_STORAGE_KEY, JSON.stringify(bookmarks));
    } catch (reason) {
      setError(`Could not save browser history or bookmarks: ${String(reason)}`);
    }
  }, [historyPages, bookmarks, storageReady]);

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

  async function createTab() {
    const tab: BrowserTab = {
      id: String(nextId.current++),
      title: NEW_TAB_TITLE,
      url: NEW_TAB_URL,
    };
    setTabs((current) => [...current, tab]);
    try {
      await activateTab(tab);
    } catch (reason) {
      setError(String(reason));
    }
  }

  async function closeTab(tabId: string) {
    const index = tabs.findIndex((tab) => tab.id === tabId);
    const closedTab = tabs[index];
    const remaining = tabs.filter((tab) => tab.id !== tabId);
    setTabs(remaining);
    delete internalNavigationHistory.current[tabId];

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
    if (rememberInternalHistory && isInternal && currentTab && currentTab.url !== url) {
      const history = internalNavigationHistory.current[activeId] ?? [];
      internalNavigationHistory.current[activeId] = [...history, currentTab.url].slice(-50);
    }
    setAddress(isNewTabUrl(url) ? "" : url);
    setTabs((current) =>
      current.map((tab) =>
        tab.id === activeId
          ? { ...tab, url, title: fallbackTabTitle(url) }
          : tab,
      ),
    );
    if (!isInternal) {
      const page = { title: fallbackTabTitle(url), url };
      setHistoryPages((current) => [page, ...current.filter((item) => item.url !== url)].slice(0, 200));
    }
    setError("");
    try {
      await invoke(isInternal ? "open_tab" : "navigate_tab", { tabId: activeId, url });
    } catch (reason) {
      setError(String(reason));
    }
  }

  async function navigate(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    await navigateTo(resolveAddress(address));
  }

  async function runHistoryAction(
    action: "goBack" | "goForward" | "reload" | "hardReload" | "stop" | "zoomIn" | "zoomOut" | "zoomReset",
  ) {
    if (!activeId) return;
    if (action === "goBack" && activeTab && isInternalBrowserUrl(activeTab.url)) {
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
            const active = actions.tabs.find((tab) => tab.id === actions.activeId);
            if (active && !isNewTabUrl(active.url)) {
              void actions.runHistoryAction(shortcut === "hard-reload" ? "hardReload" : "reload");
            }
          }
          break;
        case "back":
        case "forward":
          if (actions.activeId) {
            void actions.runHistoryAction(shortcut === "back" ? "goBack" : "goForward");
          }
          break;
        case "zoom-in":
        case "zoom-out":
        case "zoom-reset":
          if (actions.activeId) {
            const action = shortcut === "zoom-in" ? "zoomIn" : shortcut === "zoom-out" ? "zoomOut" : "zoomReset";
            void actions.runHistoryAction(action);
          }
          break;
        case "new-window":
          void invoke("new_browser_window").catch((reason) => setError(String(reason)));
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
          void navigateTo("droothe://settings");
          break;
        case "bookmark":
          actions.bookmark();
          break;
        case "find":
          if (actions.activeId) {
            void invoke("open_find_bar", { tabId: actions.activeId }).catch((reason) => setError(String(reason)));
          }
          break;
        case "escape": {
          setIsBookmarksOpen(false);
          const activeId = actions.activeId;
          if (activeId) {
            void invoke("escape_page_action", { tabId: activeId })
              .then(() => setLoadingByTab((current) => ({ ...current, [activeId]: false })))
              .catch((reason) => setError(String(reason)));
          }
          break;
        }
        case "fullscreen":
          void invoke("toggle_fullscreen").catch((reason) => setError(String(reason)));
          break;
        case "devtools":
          void invoke("toggle_devtools").catch((reason) => setError(String(reason)));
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
          const currentIndex = actions.tabs.findIndex((tab) => tab.id === actions.activeId);
          const offset = shortcut === "next-tab" ? 1 : -1;
          const nextIndex = (currentIndex + offset + actions.tabs.length) % actions.tabs.length;
          const nextTab = actions.tabs[nextIndex];
          if (nextTab) void activateTab(nextTab).catch((reason) => setError(String(reason)));
          break;
        }
        default: {
          const tabIndex = shortcut.startsWith("tab-") ? Number(shortcut.slice(4)) : 0;
          if (tabIndex < 1 || tabIndex > 9 || actions.tabs.length === 0) break;
          const tab = actions.tabs[tabIndex === 9 ? actions.tabs.length - 1 : tabIndex - 1];
          if (tab) void activateTab(tab).catch((reason) => setError(String(reason)));
        }
      }
    }

    function onKeyDown(event: KeyboardEvent) {
      const key = event.key.toLowerCase();
      const modifier = event.ctrlKey || event.metaKey;
      let shortcut: string | undefined;

      if (modifier && event.shiftKey && key === "t") shortcut = "restore-tab";
      else if (event.altKey && !modifier && !event.shiftKey && key === "g") shortcut = "toggle-gemini-panel";
      else if (modifier && event.shiftKey && key === "r") shortcut = "hard-reload";
      else if (modifier && event.shiftKey && key === "i") shortcut = "devtools";
      else if (modifier && !event.shiftKey && key === "t") shortcut = "new-tab";
      else if (modifier && !event.shiftKey && (key === "w" || key === "f4")) shortcut = "close-tab";
      else if (modifier && !event.shiftKey && key === "n") shortcut = "new-window";
      else if (modifier && !event.shiftKey && key === "h") shortcut = "history";
      else if (modifier && !event.shiftKey && key === "j") shortcut = "downloads";
      else if (modifier && !event.shiftKey && key === ",") shortcut = "settings";
      else if (modifier && !event.shiftKey && key === "d") shortcut = "bookmark";
      else if (modifier && !event.shiftKey && key === "f") shortcut = "find";
      else if (modifier && (key === "+" || key === "=")) shortcut = "zoom-in";
      else if (modifier && !event.shiftKey && key === "-") shortcut = "zoom-out";
      else if (modifier && !event.shiftKey && key === "0") shortcut = "zoom-reset";
      else if (event.key === "F12") shortcut = "devtools";
      else if (event.key === "F11") shortcut = "fullscreen";
      else if (event.key === "F5" && !modifier) shortcut = "reload";
      else if (modifier && !event.shiftKey && key === "r") shortcut = "reload";
      else if (event.key === "F6" && !modifier) shortcut = "focus-address";
      else if (modifier && !event.shiftKey && key === "l") shortcut = "focus-address";
      else if (event.altKey && !modifier && !event.shiftKey && key === "d") shortcut = "focus-address";
      else if (
        event.key === '"' &&
        !(
          event.target instanceof Element &&
          event.target.closest('input, textarea, [contenteditable="true"]')
        )
      ) {
        shortcut = "toggle-scratchpad";
      } else if (modifier && (key === "tab" || key === "pagedown")) {
        shortcut = event.shiftKey && key === "tab" ? "previous-tab" : "next-tab";
      } else if (modifier && key === "pageup") {
        shortcut = "previous-tab";
      } else if (modifier && !event.shiftKey && /^[1-9]$/.test(event.key)) {
        shortcut = `tab-${event.key}`;
      } else if (event.altKey && !modifier && key === "arrowleft") {
        shortcut = "back";
      } else if (event.altKey && !modifier && key === "arrowright") {
        shortcut = "forward";
      } else if (!modifier && !event.altKey && key === "backspace" && !(event.target instanceof Element && event.target.closest('input, textarea, select, [contenteditable="true"]'))) {
        shortcut = "back";
      } else if (event.key === "Escape") {
        shortcut = "escape";
      }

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
      const stopLoadListener = await listen<string>("tab-load-state", (event) => {
        const [tabId, loading] = event.payload.split("|");
        if (!tabId) return;
        setLoadingByTab((current) => ({ ...current, [tabId]: loading === "true" }));
      });
      if (cancelled) {
        stopLoadListener();
        return;
      }
      unlistenLoad = stopLoadListener;

      const stopTitleListener = await listen<TabTitleUpdate>("tab-title-updated", (event) => {
        const { tabId, title } = event.payload;
        setTabs((current) =>
          current.map((tab) =>
            tab.id === tabId
              ? { ...tab, title: title.trim() || fallbackTabTitle(tab.url) }
              : tab,
          ),
        );
      });
      if (cancelled) {
        stopTitleListener();
        return;
      }
      unlistenTitle = stopTitleListener;

      const stopNavigationListener = await listen<TabNavigationUpdate>("tab-navigated", (event) => {
        const { tabId, url } = event.payload;
        if (!/^https?:\/\//i.test(url)) return;
        setTabs((current) => current.map((tab) => tab.id === tabId ? { ...tab, url } : tab));
        if (activeIdRef.current === tabId) setAddress(url);
        const page = { title: fallbackTabTitle(url), url };
        setHistoryPages((current) => [page, ...current.filter((item) => item.url !== url)].slice(0, 200));
      });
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
          const viewportWidth = rect.width > 0 ? rect.width : innerSize.width / scaleFactor;
          const height = Math.max(1, innerSize.height / scaleFactor - 84);
          const rightPanelOpen = isRightPanelOpen && !isVaultOpen && !isImportOpen;
          const leftOffset = geminiPanelOpen ? geminiPanelWidth : 0;
          const rightOffset =
            (isScratchpadOpen ? SCRATCHPAD_WIDTH : 0) +
            (rightPanelOpen ? DEFAULT_GEMINI_PANEL_WIDTH : 0);
          const width = Math.max(200, viewportWidth - leftOffset - rightOffset);
          await invoke("sync_active_webview_bounds", {
            x: leftOffset,
            y: 84,
            width,
            height,
            scratchpadOpen: isScratchpadOpen,
            geminiPanelOpen,
            geminiPanelWidth,
            rightPanelOpen,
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
  ]);

  return (
    <div className="relative flex h-full w-full flex-col overflow-hidden bg-[var(--bg-shell)] text-[var(--text-primary)]">
      <header className="flex h-[84px] w-full shrink-0 flex-col overflow-hidden">
        <TitleTabBar
          tabs={tabs}
          activeId={activeId}
          onActivate={(tab) => void activateTab(tab).catch((reason) => setError(String(reason)))}
          onClose={(tabId) => void closeTab(tabId)}
          onCreate={() => void createTab()}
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
            void navigateTo("droothe://settings");
          }}
          onError={handleError}
        />
        {activeTab && <span className="sr-only">{activeTab.title}</span>}
      </header>
      <div ref={viewportRef} className="relative min-h-0 flex-1 overflow-hidden">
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
              <NewTabView onNavigate={(url) => void navigateTo(url)} onError={handleError} />
            ) : activeInternalPage ? (
              <InternalBrowserPage
                page={activeInternalPage}
                history={historyPages}
                onNavigate={(url) => void navigateTo(url)}
                onClearHistory={() => setHistoryPages([])}
                onOpenVault={() => setIsVaultOpen(true)}
                onOpenImport={() => setIsImportOpen(true)}
                onOpenDownloads={() =>
                  void invoke("open_downloads").catch((reason) => setError(String(reason)))
                }
                onToggleScratchpad={() => setIsScratchpadOpen((open) => !open)}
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
          currentPage={activeTab ? { title: activeTab.title, url: activeTab.url } : null}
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
            <button type="button" aria-label="Close saved pages" onClick={() => setIsBookmarksOpen(false)} className="rounded px-2 py-1 text-[var(--text-secondary)] hover:bg-[var(--bg-hover)]">×</button>
          </header>
          <div className="min-h-0 flex-1 overflow-y-auto p-2">
            {bookmarks.length === 0 ? (
              <p className="p-5 text-center text-xs text-[var(--text-muted)]">Henüz yer imi yok.</p>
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
                  <span className="w-full truncate text-xs font-medium text-[var(--text-primary)]">{page.title}</span>
                  <span className="w-full truncate text-[10px] text-[var(--text-muted)]">{page.url}</span>
                </button>
              ))
            )}
          </div>
        </aside>
      )}
      {notice && (
        <div role="status" className="absolute bottom-4 left-1/2 z-[70] -translate-x-1/2 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3 py-2 text-xs shadow-lg">
          {notice}
        </div>
      )}
    </div>
  );
}

export default App;
