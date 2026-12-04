import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  Bookmark,
  Check,
  Clock,
  Cookie,
  Copy,
  Download,
  ExternalLink,
  Eye,
  EyeOff,
  Globe,
  KeyRound,
  RefreshCw,
  Search,
  X,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import {
  BrowserImportResponse,
  DetectedBrowser,
  ImportedBookmark,
  ImportedHistoryItem,
  ImportedPassword,
  loadImportedBookmarks,
  loadImportedHistory,
  loadImportedPasswords,
  mergeImportedData,
} from "../lib/importedData";

type ImportBrowserModalProps = {
  open: boolean;
  onClose: () => void;
  onNavigate: (url: string) => void;
  onError: (message: string) => void;
};

type ActiveTab = "import" | "bookmarks" | "passwords" | "history";

export default function ImportBrowserModal({
  open,
  onClose,
  onNavigate,
  onError,
}: ImportBrowserModalProps) {
  const [activeTab, setActiveTab] = useState<ActiveTab>("import");
  const [browsers, setBrowsers] = useState<DetectedBrowser[]>([]);
  const [selectedId, setSelectedId] = useState<string>("");
  const [detecting, setDetecting] = useState(false);
  const [importing, setImporting] = useState(false);
  const [result, setResult] = useState<BrowserImportResponse | null>(null);
  const [cookieReceiverStatus, setCookieReceiverStatus] = useState("");

  const [optBookmarks, setOptBookmarks] = useState(true);
  const [optCookies, setOptCookies] = useState(true);
  const [optPasswords, setOptPasswords] = useState(true);
  const [optHistory, setOptHistory] = useState(true);

  const [bookmarks, setBookmarks] = useState<ImportedBookmark[]>([]);
  const [passwords, setPasswords] = useState<ImportedPassword[]>([]);
  const [history, setHistory] = useState<ImportedHistoryItem[]>([]);
  const [search, setSearch] = useState("");
  const [revealedIds, setRevealedIds] = useState<Record<string, boolean>>({});
  const [copiedId, setCopiedId] = useState<string>("");

  async function refreshBrowsers() {
    setDetecting(true);
    try {
      const list = await invoke<DetectedBrowser[]>("detect_installed_browsers");
      setBrowsers(list);
      if (list.length > 0 && !list.some((b) => b.id === selectedId)) {
        setSelectedId(list[0].id);
      }
    } catch (reason) {
      onError(String(reason));
    } finally {
      setDetecting(false);
    }
  }

  useEffect(() => {
    if (!open) return;
    setBookmarks(loadImportedBookmarks());
    setPasswords(loadImportedPasswords());
    setHistory(loadImportedHistory());
    void refreshBrowsers();
  }, [open]);

  useEffect(() => {
    if (!open) return;
    let unlisten: (() => void) | undefined;
    let cancelled = false;

    void listen<number>("cookies-imported", (event) => {
      setResult((current) => {
        const summary = current ?? {
          browserName: "",
          profileName: "",
          bookmarks: [],
          passwords: [],
          history: [],
          cookiesImported: 0,
          cookiesSkipped: 0,
          cookiesAppBound: 0,
          passwordsAppBound: 0,
          warnings: [],
        };
        const warning = "Eklenti üzerinden çerezler aktarıldı";
        return {
          ...summary,
          cookiesImported: event.payload,
          warnings: summary.warnings.includes(warning)
            ? summary.warnings
            : [...summary.warnings, warning],
        };
      });
    })
      .then((stopListening) => {
        if (cancelled) stopListening();
        else unlisten = stopListening;
      })
      .catch((reason) => onError(String(reason)));

    return () => {
      cancelled = true;
      unlisten?.();
    };
  }, [open, onError]);

  const selectedBrowser = useMemo(
    () => browsers.find((b) => b.id === selectedId) ?? null,
    [browsers, selectedId],
  );

  useEffect(() => {
    if (!selectedBrowser) return;
    setOptBookmarks(selectedBrowser.available.bookmarks);
    setOptCookies(selectedBrowser.available.cookies);
    setOptPasswords(selectedBrowser.available.passwords);
    setOptHistory(selectedBrowser.available.history);
  }, [selectedBrowser]);

  const filteredBookmarks = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return bookmarks.slice(0, 200);
    return bookmarks
      .filter(
        (b) =>
          b.title.toLowerCase().includes(q) ||
          b.url.toLowerCase().includes(q) ||
          b.folder.toLowerCase().includes(q),
      )
      .slice(0, 200);
  }, [bookmarks, search]);

  const filteredPasswords = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return passwords.slice(0, 200);
    return passwords
      .filter(
        (p) =>
          p.originUrl.toLowerCase().includes(q) ||
          p.username.toLowerCase().includes(q),
      )
      .slice(0, 200);
  }, [passwords, search]);

  const filteredHistory = useMemo(() => {
    const q = search.trim().toLowerCase();
    if (!q) return history.slice(0, 200);
    return history
      .filter(
        (h) =>
          h.title.toLowerCase().includes(q) || h.url.toLowerCase().includes(q),
      )
      .slice(0, 200);
  }, [history, search]);

  if (!open) return null;

  async function handleImport() {
    if (!selectedBrowser) return;
    setImporting(true);
    setResult(null);
    try {
      const response = await invoke<BrowserImportResponse>("import_browser_data", {
        request: {
          profilePath: selectedBrowser.profilePath,
          userDataPath: selectedBrowser.userDataPath,
          browserName: selectedBrowser.browserName,
          browserKind: selectedBrowser.browserKind,
          profileName: selectedBrowser.profileName,
          importBookmarks: optBookmarks && selectedBrowser.available.bookmarks,
          importCookies: optCookies && selectedBrowser.available.cookies,
          importPasswords: optPasswords && selectedBrowser.available.passwords,
          importHistory: optHistory && selectedBrowser.available.history,
        },
      });
      const merged = mergeImportedData(response);
      setBookmarks(merged.bookmarks);
      setPasswords(merged.passwords);
      setHistory(merged.history);
      setResult(response);
    } catch (reason) {
      onError(String(reason));
    } finally {
      setImporting(false);
    }
  }

  async function handleStartCookieReceiver() {
    try {
      await invoke("start_cookie_receiver");
      setCookieReceiverStatus(
        "127.0.0.1:48921 dinleniyor... Brave/Chrome'da eklenti ikonuna tıklayın.",
      );
    } catch (reason) {
      onError(String(reason));
    }
  }

  function handleCopy(id: string, value: string) {
    void navigator.clipboard.writeText(value);
    setCopiedId(id);
    window.setTimeout(() => {
      setCopiedId((current) => (current === id ? "" : current));
    }, 1500);
  }

  function openUrl(url: string) {
    onNavigate(url);
    onClose();
  }

  const canImport =
    Boolean(selectedBrowser) &&
    !importing &&
    ((optBookmarks && selectedBrowser?.available.bookmarks) ||
      (optCookies && selectedBrowser?.available.cookies) ||
      (optPasswords && selectedBrowser?.available.passwords) ||
      (optHistory && selectedBrowser?.available.history));

  return (
    <div
      className="shell-modal-backdrop absolute inset-0 z-50 flex items-center justify-center bg-black/45 p-4 backdrop-blur-sm"
      role="dialog"
      aria-modal="true"
      aria-label="Tarayıcı Verilerini Aktar"
    >
      <section className="flex max-h-[85vh] w-full max-w-2xl flex-col overflow-hidden rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] shadow-2xl">
        <header className="flex items-center justify-between border-b border-[var(--border-subtle)] px-5 py-3.5">
          <div className="flex items-center gap-2.5">
            <Download size={18} className="text-[var(--accent-primary)]" />
            <div>
              <h2 className="text-sm font-semibold">Tarayıcı Veri Aktarımı</h2>
              <p className="text-[11px] text-[var(--text-muted)]">
                Chrome, Edge, Brave, Opera, Vivaldi ve Firefox profillerinden içe aktar
              </p>
            </div>
          </div>
          <button
            type="button"
            aria-label="Kapat"
            onClick={onClose}
            className="flex h-7 w-7 items-center justify-center rounded-md text-[var(--text-muted)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
          >
            <X size={16} />
          </button>
        </header>

        <nav className="flex items-center gap-1 border-b border-[var(--border-subtle)] px-4 py-2 text-xs">
          {(
            [
              { id: "import", label: "İçe Aktar", icon: Download },
              { id: "bookmarks", label: `Yer İmleri (${bookmarks.length})`, icon: Bookmark },
              { id: "passwords", label: `Şifreler (${passwords.length})`, icon: KeyRound },
              { id: "history", label: `Geçmiş (${history.length})`, icon: Clock },
            ] as const
          ).map(({ id, label, icon: Icon }) => (
            <button
              key={id}
              type="button"
              onClick={() => {
                setActiveTab(id);
                setSearch("");
              }}
              className={`flex items-center gap-1.5 rounded-lg px-3 py-1.5 font-medium transition-colors ${
                activeTab === id
                  ? "bg-[var(--accent-primary)] text-white"
                  : "text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
              }`}
            >
              <Icon size={13} />
              {label}
            </button>
          ))}
        </nav>

        <div className="min-h-0 flex-1 overflow-y-auto p-5">
          {activeTab === "import" && (
            <div className="space-y-4">
              <div className="flex items-center justify-between">
                <span className="text-xs font-medium text-[var(--text-secondary)]">
                  Algılanan Tarayıcı Profilleri
                </span>
                <button
                  type="button"
                  onClick={() => void refreshBrowsers()}
                  disabled={detecting}
                  className="flex items-center gap-1 rounded-md px-2 py-1 text-xs text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)] disabled:opacity-50"
                >
                  <RefreshCw size={12} className={detecting ? "animate-spin" : ""} />
                  Yenile
                </button>
              </div>

              {browsers.length === 0 ? (
                <div className="rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-omnibox)] p-4 text-center text-xs text-[var(--text-muted)]">
                  {detecting
                    ? "Yüklü tarayıcılar taranıyor..."
                    : "Bilgisayarda içe aktarılabilir tarayıcı profili bulunamadı."}
                </div>
              ) : (
                <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                  {browsers.map((browser) => {
                    const active = browser.id === selectedId;
                    return (
                      <button
                        key={browser.id}
                        type="button"
                        onClick={() => setSelectedId(browser.id)}
                        className={`flex items-start gap-3 rounded-xl border p-3 text-left transition-colors ${
                          active
                            ? "border-[var(--accent-primary)] bg-[var(--accent-glow)]"
                            : "border-[var(--border-subtle)] bg-[var(--bg-omnibox)] hover:border-[var(--text-muted)]"
                        }`}
                      >
                        <Globe
                          size={18}
                          className={
                            active
                              ? "mt-0.5 shrink-0 text-[var(--accent-primary)]"
                              : "mt-0.5 shrink-0 text-[var(--text-muted)]"
                          }
                        />
                        <div className="min-w-0 flex-1">
                          <div className="truncate text-xs font-semibold text-[var(--text-primary)]">
                            {browser.browserName}
                          </div>
                          <div className="truncate text-[11px] text-[var(--text-muted)]">
                            Profil: {browser.profileName}
                          </div>
                        </div>
                      </button>
                    );
                  })}
                </div>
              )}

              {selectedBrowser && (
                <div className="rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-omnibox)] p-4">
                  <div className="mb-3 text-xs font-medium text-[var(--text-secondary)]">
                    Aktarılacak Veriler
                  </div>
                  <div className="grid grid-cols-2 gap-2.5 text-xs">
                    {[
                      {
                        key: "bookmarks",
                        label: "Yer İmleri",
                        icon: Bookmark,
                        available: selectedBrowser.available.bookmarks,
                        checked: optBookmarks,
                        onChange: setOptBookmarks,
                      },
                      {
                        key: "cookies",
                        label: "Çerezler (Oturumlar)",
                        icon: Cookie,
                        available: selectedBrowser.available.cookies,
                        checked: optCookies,
                        onChange: setOptCookies,
                      },
                      {
                        key: "passwords",
                        label: "Kayıtlı Şifreler",
                        icon: KeyRound,
                        available: selectedBrowser.available.passwords,
                        checked: optPasswords,
                        onChange: setOptPasswords,
                      },
                      {
                        key: "history",
                        label: "Tarama Geçmişi (Son 500)",
                        icon: Clock,
                        available: selectedBrowser.available.history,
                        checked: optHistory,
                        onChange: setOptHistory,
                      },
                    ].map(({ key, label, icon: Icon, available, checked, onChange }) => (
                      <label
                        key={key}
                        className={`flex items-center gap-2 rounded-lg border border-[var(--border-subtle)] px-3 py-2 ${
                          available
                            ? "cursor-pointer hover:bg-[var(--bg-hover)]"
                            : "cursor-not-allowed opacity-45"
                        }`}
                      >
                        <input
                          type="checkbox"
                          disabled={!available}
                          checked={available && checked}
                          onChange={(e) => onChange(e.target.checked)}
                          className="accent-[var(--accent-primary)]"
                        />
                        <Icon size={14} className="text-[var(--text-secondary)]" />
                        <span>{label}</span>
                      </label>
                    ))}
                  </div>
                  <p className="mt-2.5 text-[11px] text-[var(--text-muted)]">
                    İpucu: Çerez veya şifre dosyası kilitliyse ilgili tarayıcıyı kapatıp tekrar deneyin.
                  </p>
                </div>
              )}

              <button
                type="button"
                disabled={!canImport}
                onClick={() => void handleImport()}
                className="flex h-10 w-full items-center justify-center gap-2 rounded-xl bg-[var(--accent-primary)] text-xs font-semibold text-white disabled:cursor-not-allowed disabled:opacity-50"
              >
                <Download size={14} />
                {importing ? "Veriler çözülüyor ve aktarılıyor..." : "Seçili Verileri İçe Aktar"}
              </button>

              <button
                type="button"
                onClick={() => void handleStartCookieReceiver()}
                className="flex h-10 w-full items-center justify-center gap-2 rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-omnibox)] text-xs font-semibold text-[var(--text-primary)] hover:bg-[var(--bg-hover)]"
              >
                <Cookie size={14} />
                Eklenti ile Çerezleri Aktar
              </button>

              {cookieReceiverStatus && (
                <p className="text-center text-[11px] text-[var(--text-secondary)]">
                  {cookieReceiverStatus}
                </p>
              )}

              {result && (
                <div className="space-y-2 rounded-xl border border-emerald-500/30 bg-emerald-500/10 p-3.5 text-xs">
                  <div className="font-semibold text-emerald-400">
                    {result.browserName
                      ? `${result.browserName} (${result.profileName}) aktarımı tamamlandı`
                      : "Eklenti üzerinden çerez aktarımı tamamlandı"}
                  </div>
                  <div className="grid grid-cols-2 gap-1.5 text-[var(--text-secondary)] sm:grid-cols-4">
                    <div>Yer imi: {result.bookmarks.length}</div>
                    <div>Çerez: {result.cookiesImported}</div>
                    <div>Şifre: {result.passwords.length}</div>
                    <div>Geçmiş: {result.history.length}</div>
                  </div>
                  {result.warnings.length > 0 && (
                    <ul className="mt-1 list-disc space-y-0.5 pl-4 text-[11px] text-amber-300">
                      {result.warnings.map((warning, idx) => (
                        <li key={idx}>{warning}</li>
                      ))}
                    </ul>
                  )}
                </div>
              )}
            </div>
          )}

          {activeTab !== "import" && (
            <div className="space-y-3">
              <div className="flex items-center gap-2 rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-omnibox)] px-3 py-2">
                <Search size={14} className="text-[var(--text-muted)]" />
                <input
                  value={search}
                  onChange={(e) => setSearch(e.target.value)}
                  placeholder="Ara..."
                  className="w-full bg-transparent text-xs outline-none"
                />
              </div>

              {activeTab === "bookmarks" && (
                <div className="space-y-1.5">
                  {filteredBookmarks.length === 0 ? (
                    <p className="py-8 text-center text-xs text-[var(--text-muted)]">
                      Henüz aktarılmış yer imi yok.
                    </p>
                  ) : (
                    filteredBookmarks.map((bm) => (
                      <button
                        key={bm.id + bm.url}
                        type="button"
                        onClick={() => openUrl(bm.url)}
                        className="flex w-full items-center justify-between gap-3 rounded-lg border border-transparent px-3 py-2 text-left hover:border-[var(--border-subtle)] hover:bg-[var(--bg-hover)]"
                      >
                        <div className="min-w-0 flex-1">
                          <div className="truncate text-xs font-medium text-[var(--text-primary)]">
                            {bm.title}
                          </div>
                          <div className="truncate text-[11px] text-[var(--text-muted)]">
                            {bm.folder ? `${bm.folder} • ` : ""}
                            {bm.url}
                          </div>
                        </div>
                        <ExternalLink size={13} className="shrink-0 text-[var(--text-muted)]" />
                      </button>
                    ))
                  )}
                </div>
              )}

              {activeTab === "passwords" && (
                <div className="space-y-1.5">
                  {filteredPasswords.length === 0 ? (
                    <p className="py-8 text-center text-xs text-[var(--text-muted)]">
                      Henüz aktarılmış şifre yok.
                    </p>
                  ) : (
                    filteredPasswords.map((pw) => {
                      const revealed = Boolean(revealedIds[pw.id]);
                      return (
                        <div
                          key={pw.id + pw.originUrl + pw.username}
                          className="flex items-center justify-between gap-3 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-omnibox)] px-3 py-2"
                        >
                          <div className="min-w-0 flex-1">
                            <div className="truncate text-xs font-medium text-[var(--text-primary)]">
                              {pw.originUrl}
                            </div>
                            <div className="truncate text-[11px] text-[var(--text-muted)]">
                              {pw.username || "(kullanıcı adı yok)"} •{" "}
                              <span className="font-mono">
                                {revealed ? pw.password : "••••••••••••"}
                              </span>
                            </div>
                          </div>
                          <div className="flex shrink-0 items-center gap-1">
                            <button
                              type="button"
                              title="Şifreyi göster/gizle"
                              onClick={() =>
                                setRevealedIds((prev) => ({
                                  ...prev,
                                  [pw.id]: !prev[pw.id],
                                }))
                              }
                              className="flex h-7 w-7 items-center justify-center rounded-md text-[var(--text-muted)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
                            >
                              {revealed ? <EyeOff size={13} /> : <Eye size={13} />}
                            </button>
                            <button
                              type="button"
                              title="Kullanıcı adını kopyala"
                              onClick={() => handleCopy(`${pw.id}-user`, pw.username)}
                              className="rounded-md px-2 py-1 text-[11px] text-[var(--text-secondary)] hover:bg-[var(--bg-hover)]"
                            >
                              {copiedId === `${pw.id}-user` ? "Kopyalandı" : "Kullanıcı"}
                            </button>
                            <button
                              type="button"
                              title="Şifreyi kopyala"
                              onClick={() => handleCopy(`${pw.id}-pass`, pw.password)}
                              className="flex items-center gap-1 rounded-md px-2 py-1 text-[11px] text-[var(--accent-primary)] hover:bg-[var(--bg-hover)]"
                            >
                              {copiedId === `${pw.id}-pass` ? (
                                <Check size={12} />
                              ) : (
                                <Copy size={12} />
                              )}
                              Şifre
                            </button>
                          </div>
                        </div>
                      );
                    })
                  )}
                </div>
              )}

              {activeTab === "history" && (
                <div className="space-y-1.5">
                  {filteredHistory.length === 0 ? (
                    <p className="py-8 text-center text-xs text-[var(--text-muted)]">
                      Henüz aktarılmış geçmiş yok.
                    </p>
                  ) : (
                    filteredHistory.map((item) => (
                      <button
                        key={item.url}
                        type="button"
                        onClick={() => openUrl(item.url)}
                        className="flex w-full items-center justify-between gap-3 rounded-lg border border-transparent px-3 py-2 text-left hover:border-[var(--border-subtle)] hover:bg-[var(--bg-hover)]"
                      >
                        <div className="min-w-0 flex-1">
                          <div className="truncate text-xs font-medium text-[var(--text-primary)]">
                            {item.title}
                          </div>
                          <div className="truncate text-[11px] text-[var(--text-muted)]">
                            {item.visitCount} ziyaret • {item.url}
                          </div>
                        </div>
                        <ExternalLink size={13} className="shrink-0 text-[var(--text-muted)]" />
                      </button>
                    ))
                  )}
                </div>
              )}
            </div>
          )}
        </div>
      </section>
    </div>
  );
}
