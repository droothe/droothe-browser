import {
  Download,
  History,
  KeyRound,
  Palette,
  StickyNote,
  Trash2,
  X,
} from "lucide-react";
import { browserThemes, useBrowserTheme } from "../theme/BrowserThemeContext";
import { InternalPage } from "../utils/address";

type SavedPage = { title: string; url: string };
type BrowserTab = { id: string; title: string; url: string };

type InternalBrowserPageProps = {
  page: InternalPage;
  history: SavedPage[];
  bookmarks: SavedPage[];
  tabs: BrowserTab[];
  fileUrl?: string;
  fileName?: string;
  onNavigate: (url: string) => void;
  onClearHistory: () => void;
  onOpenVault: () => void;
  onOpenImport: () => void;
  onOpenDownloads: () => void;
  onToggleScratchpad: () => void;
  onCloseTab: (tabId: string) => void;
  onOpenPrivateWindow: () => void;
};

const pageUrls: { page: InternalPage; label: string; url: string }[] = [
  { page: "settings", label: "Ayarlar", url: "droothe://settings" },
  { page: "downloads", label: "İndirilenler", url: "droothe://downloads" },
  { page: "history", label: "Geçmiş", url: "droothe://history" },
  { page: "bookmarks", label: "Yer İşaretleri", url: "droothe://bookmarks" },
  { page: "help", label: "Kısayollar", url: "droothe://help" },
  {
    page: "task-manager",
    label: "Görev Yöneticisi",
    url: "droothe://task-manager",
  },
  { page: "profile", label: "Profiller", url: "droothe://profile" },
];

export default function InternalBrowserPage({
  page,
  history,
  bookmarks,
  tabs,
  fileUrl,
  fileName,
  onNavigate,
  onClearHistory,
  onOpenVault,
  onOpenImport,
  onOpenDownloads,
  onToggleScratchpad,
  onCloseTab,
  onOpenPrivateWindow,
}: InternalBrowserPageProps) {
  const { theme, setTheme } = useBrowserTheme();
  const currentPage = pageUrls.find((item) => item.page === page);

  return (
    <main className="h-full overflow-y-auto bg-[var(--bg-shell)]">
      <div className="mx-auto max-w-5xl px-6 py-10">
        <header className="mb-8">
          <p className="mb-2 font-mono text-xs text-[var(--text-muted)]">
            {page === "file" ? fileName : currentPage?.url}
          </p>
          <h1 className="text-2xl font-semibold text-[var(--text-primary)]">
            {page === "file" ? fileName : currentPage?.label}
          </h1>
          <nav className="mt-5 flex gap-2 border-b border-[var(--border-subtle)]">
            {pageUrls.map((item) => (
              <button
                key={item.page}
                type="button"
                aria-current={page === item.page ? "page" : undefined}
                onClick={() => onNavigate(item.url)}
                className={`border-b-2 px-3 py-2 text-sm ${
                  page === item.page
                    ? "border-[var(--accent-primary)] text-[var(--text-primary)]"
                    : "border-transparent text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                }`}
              >
                {item.label}
              </button>
            ))}
          </nav>
        </header>

        {page === "settings" && (
          <div className="space-y-5">
            <section className="rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-5">
              <div className="mb-4 flex items-center gap-2">
                <Palette size={17} className="text-[var(--accent-primary)]" />
                <h2 className="text-sm font-semibold">Görünüm</h2>
              </div>
              <p className="mb-4 text-xs text-[var(--text-muted)]">
                Tarayıcı temasını seçin.
              </p>
              <div className="grid gap-2 sm:grid-cols-3">
                {browserThemes.map((option) => (
                  <button
                    key={option.id}
                    type="button"
                    aria-pressed={theme === option.id}
                    onClick={() => setTheme(option.id)}
                    className={`rounded-xl border px-4 py-3 text-left text-sm transition-colors ${
                      theme === option.id
                        ? "border-[var(--accent-primary)] bg-[var(--accent-glow)] text-[var(--text-primary)]"
                        : "border-[var(--border-subtle)] text-[var(--text-secondary)] hover:bg-[var(--bg-hover)]"
                    }`}
                  >
                    {option.label}
                  </button>
                ))}
              </div>
            </section>

            <section className="rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-5">
              <h2 className="mb-4 text-sm font-semibold">Tarayıcı araçları</h2>
              <div className="grid gap-2 sm:grid-cols-3">
                <button
                  type="button"
                  onClick={onOpenVault}
                  className="flex items-center gap-3 rounded-xl border border-[var(--border-subtle)] p-4 text-left text-sm hover:bg-[var(--bg-hover)]"
                >
                  <KeyRound
                    size={17}
                    className="text-[var(--accent-primary)]"
                  />
                  Kasa
                </button>
                <button
                  type="button"
                  onClick={onOpenImport}
                  className="flex items-center gap-3 rounded-xl border border-[var(--border-subtle)] p-4 text-left text-sm hover:bg-[var(--bg-hover)]"
                >
                  <Download
                    size={17}
                    className="text-[var(--accent-primary)]"
                  />
                  Tarayıcı verilerini aktar
                </button>
                <button
                  type="button"
                  onClick={onToggleScratchpad}
                  className="flex items-center gap-3 rounded-xl border border-[var(--border-subtle)] p-4 text-left text-sm hover:bg-[var(--bg-hover)]"
                >
                  <StickyNote
                    size={17}
                    className="text-[var(--accent-primary)]"
                  />
                  Hızlı not defteri
                </button>
              </div>
            </section>
          </div>
        )}

        {page === "downloads" && (
          <section className="rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-6">
            <div className="mb-3 flex items-center gap-2">
              <Download size={18} className="text-[var(--accent-primary)]" />
              <h2 className="text-sm font-semibold">İndirilen dosyalar</h2>
            </div>
            <p className="mb-5 text-sm text-[var(--text-secondary)]">
              İndirmeler Droothe İndirme Yöneticisi üzerinden yönetilir.
            </p>
            <button
              type="button"
              onClick={onOpenDownloads}
              className="rounded-lg bg-[var(--accent-primary)] px-4 py-2.5 text-sm font-medium text-white hover:opacity-90"
            >
              İndirme yöneticisini aç
            </button>
          </section>
        )}

        {page === "history" && (
          <section className="overflow-hidden rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)]">
            <header className="flex items-center justify-between border-b border-[var(--border-subtle)] px-5 py-4">
              <div className="flex items-center gap-2">
                <History size={17} className="text-[var(--accent-primary)]" />
                <h2 className="text-sm font-semibold">
                  Son ziyaret edilen sayfalar
                </h2>
              </div>
              <button
                type="button"
                disabled={history.length === 0}
                onClick={onClearHistory}
                className="flex items-center gap-1.5 rounded-lg px-3 py-2 text-xs text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] disabled:opacity-40"
              >
                <Trash2 size={13} />
                Geçmişi temizle
              </button>
            </header>
            {history.length === 0 ? (
              <p className="p-8 text-center text-sm text-[var(--text-muted)]">
                Henüz ziyaret geçmişi yok.
              </p>
            ) : (
              <div className="divide-y divide-[var(--border-subtle)]">
                {history.map((item, index) => (
                  <button
                    key={`${item.url}-${index}`}
                    type="button"
                    onClick={() => onNavigate(item.url)}
                    className="flex w-full flex-col items-start gap-1 px-5 py-3 text-left hover:bg-[var(--bg-hover)]"
                  >
                    <span className="w-full truncate text-sm font-medium">
                      {item.title}
                    </span>
                    <span className="w-full truncate text-xs text-[var(--text-muted)]">
                      {item.url}
                    </span>
                  </button>
                ))}
              </div>
            )}
          </section>
        )}

        {page === "bookmarks" && (
          <section className="overflow-hidden rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)]">
            <header className="border-b border-[var(--border-subtle)] px-5 py-4">
              <h2 className="text-sm font-semibold">Yer İşaretleri</h2>
            </header>
            {bookmarks.length === 0 ? (
              <p className="p-8 text-center text-sm text-[var(--text-muted)]">
                Henüz yer işareti yok.
              </p>
            ) : (
              <div className="divide-y divide-[var(--border-subtle)]">
                {bookmarks.map((item, index) => (
                  <button
                    key={`${item.url}-${index}`}
                    type="button"
                    onClick={() => onNavigate(item.url)}
                    className="flex w-full flex-col items-start gap-1 px-5 py-3 text-left hover:bg-[var(--bg-hover)]"
                  >
                    <span className="w-full truncate text-sm font-medium">
                      {item.title}
                    </span>
                    <span className="w-full truncate text-xs text-[var(--text-muted)]">
                      {item.url}
                    </span>
                  </button>
                ))}
              </div>
            )}
          </section>
        )}

        {page === "help" && (
          <section className="rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-5">
            <h2 className="mb-4 text-sm font-semibold">Klavye kısayolları</h2>
            <dl className="grid gap-x-8 gap-y-3 sm:grid-cols-2">
              {[
                ["Ctrl+N", "Yeni pencere"],
                ["Ctrl+Shift+N", "Gizli pencere"],
                ["Ctrl+T", "Yeni sekme"],
                ["Ctrl+Shift+T", "Kapatılan sekmeyi aç"],
                ["Ctrl+Shift+A", "Sekmelerde ara"],
                ["Ctrl+Tab", "Sonraki sekme"],
                ["Ctrl+Shift+Tab", "Önceki sekme"],
                ["Ctrl+1–8 / Ctrl+9", "Sekmeye git"],
                ["Alt+Home", "Yeni sekme sayfası"],
                ["Alt+← / Alt+→", "Geri / İleri"],
                ["Ctrl+W", "Sekmeyi kapat"],
                ["Ctrl+Shift+W", "Pencereyi kapat"],
                ["Ctrl+Shift+PgUp/PgDn", "Sekmeyi taşı"],
                ["Ctrl+Shift+B", "Yer işaretleri çubuğu"],
                ["Ctrl+Shift+O", "Yer işaretleri"],
                ["Ctrl+H / Ctrl+J", "Geçmiş / İndirilenler"],
                ["Shift+Esc", "Görev yöneticisi"],
                ["Ctrl+F / Ctrl+G", "Bul / Sonraki eşleşme"],
                ["Ctrl+P / Ctrl+S", "Yazdır / Sayfayı kaydet"],
                ["Ctrl+O / Ctrl+U", "Dosya aç / Kaynağı göster"],
                ["F5 / Ctrl+R", "Yenile"],
                ["Shift+F5 / Ctrl+Shift+R", "Zorla yenile"],
                ["Ctrl+Shift+I / F12", "Geliştirici araçları"],
                ["Ctrl+Shift+Delete", "Tarama geçmişini temizle"],
                ["F11 / F7", "Tam ekran / İmleçle gezinme"],
                ["Ctrl+L / Ctrl+K", "Adres çubuğu"],
                ["Ctrl++ / Ctrl+- / Ctrl+0", "Yakınlaştır / Sıfırla"],
              ].map(([keys, label]) => (
                <div
                  key={keys}
                  className="flex items-start justify-between gap-4 border-b border-[var(--border-subtle)] pb-2"
                >
                  <dt className="text-xs text-[var(--text-secondary)]">
                    {label}
                  </dt>
                  <dd className="shrink-0 rounded bg-[var(--bg-shell)] px-2 py-1 font-mono text-[10px]">
                    {keys}
                  </dd>
                </div>
              ))}
            </dl>
          </section>
        )}

        {page === "task-manager" && (
          <section className="overflow-hidden rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)]">
            <header className="border-b border-[var(--border-subtle)] px-5 py-4">
              <h2 className="text-sm font-semibold">
                Açık sekmeler ({tabs.length})
              </h2>
            </header>
            <div className="divide-y divide-[var(--border-subtle)]">
              {tabs.map((tab) => (
                <div
                  key={tab.id}
                  className="flex items-center justify-between gap-4 px-5 py-3"
                >
                  <div className="min-w-0">
                    <p className="truncate text-sm font-medium">{tab.title}</p>
                    <p className="truncate text-xs text-[var(--text-muted)]">
                      {tab.url}
                    </p>
                  </div>
                  <button
                    type="button"
                    aria-label={`Close ${tab.title}`}
                    onClick={() => onCloseTab(tab.id)}
                    className="rounded p-2 text-[var(--text-muted)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
                  >
                    <X size={14} />
                  </button>
                </div>
              ))}
            </div>
          </section>
        )}

        {page === "profile" && (
          <section className="rounded-2xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-5">
            <h2 className="mb-2 text-sm font-semibold">
              Misafir olarak göz at
            </h2>
            <p className="mb-4 text-sm text-[var(--text-secondary)]">
              Gizli pencerede ziyaret geçmişi ve çerezler saklanmaz.
            </p>
            <button
              type="button"
              onClick={onOpenPrivateWindow}
              className="rounded-lg bg-[var(--accent-primary)] px-4 py-2.5 text-sm font-medium text-white hover:opacity-90"
            >
              Gizli pencere aç
            </button>
          </section>
        )}

        {page === "file" && (
          <iframe
            title={fileName || "Opened file"}
            src={fileUrl}
            className="h-[calc(100vh-180px)] w-full rounded-xl border border-[var(--border-subtle)] bg-white"
          />
        )}
      </div>
    </main>
  );
}
