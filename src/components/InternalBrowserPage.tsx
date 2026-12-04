import { Download, History, KeyRound, Palette, StickyNote, Trash2 } from "lucide-react";
import { browserThemes, useBrowserTheme } from "../theme/BrowserThemeContext";
import { InternalPage } from "../utils/address";

type SavedPage = { title: string; url: string };

type InternalBrowserPageProps = {
  page: InternalPage;
  history: SavedPage[];
  onNavigate: (url: string) => void;
  onClearHistory: () => void;
  onOpenVault: () => void;
  onOpenImport: () => void;
  onOpenDownloads: () => void;
  onToggleScratchpad: () => void;
};

const pageUrls: { page: InternalPage; label: string; url: string }[] = [
  { page: "settings", label: "Ayarlar", url: "droothe://settings" },
  { page: "downloads", label: "İndirilenler", url: "droothe://downloads" },
  { page: "history", label: "Geçmiş", url: "droothe://history" },
];

export default function InternalBrowserPage({
  page,
  history,
  onNavigate,
  onClearHistory,
  onOpenVault,
  onOpenImport,
  onOpenDownloads,
  onToggleScratchpad,
}: InternalBrowserPageProps) {
  const { theme, setTheme } = useBrowserTheme();
  const currentPage = pageUrls.find((item) => item.page === page);

  return (
    <main className="h-full overflow-y-auto bg-[var(--bg-shell)]">
      <div className="mx-auto max-w-5xl px-6 py-10">
        <header className="mb-8">
          <p className="mb-2 font-mono text-xs text-[var(--text-muted)]">
            {currentPage?.url}
          </p>
          <h1 className="text-2xl font-semibold text-[var(--text-primary)]">
            {currentPage?.label}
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
              <p className="mb-4 text-xs text-[var(--text-muted)]">Tarayıcı temasını seçin.</p>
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
                  <KeyRound size={17} className="text-[var(--accent-primary)]" />
                  Kasa
                </button>
                <button
                  type="button"
                  onClick={onOpenImport}
                  className="flex items-center gap-3 rounded-xl border border-[var(--border-subtle)] p-4 text-left text-sm hover:bg-[var(--bg-hover)]"
                >
                  <Download size={17} className="text-[var(--accent-primary)]" />
                  Tarayıcı verilerini aktar
                </button>
                <button
                  type="button"
                  onClick={onToggleScratchpad}
                  className="flex items-center gap-3 rounded-xl border border-[var(--border-subtle)] p-4 text-left text-sm hover:bg-[var(--bg-hover)]"
                >
                  <StickyNote size={17} className="text-[var(--accent-primary)]" />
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
                <h2 className="text-sm font-semibold">Son ziyaret edilen sayfalar</h2>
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
                    <span className="w-full truncate text-sm font-medium">{item.title}</span>
                    <span className="w-full truncate text-xs text-[var(--text-muted)]">{item.url}</span>
                  </button>
                ))}
              </div>
            )}
          </section>
        )}
      </div>
    </main>
  );
}
