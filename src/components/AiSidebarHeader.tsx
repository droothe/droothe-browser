import { ArrowLeftRight, RotateCw, Sparkles, X } from "lucide-react";

export type AiProvider = {
  id: string;
  label: string;
  url: string;
};

export const AI_PROVIDERS: AiProvider[] = [
  { id: "gemini", label: "Gemini", url: "https://gemini.google.com" },
  { id: "chatgpt", label: "ChatGPT", url: "https://chatgpt.com" },
  { id: "claude", label: "Claude", url: "https://claude.ai" },
  { id: "grok", label: "Grok", url: "https://grok.com" },
  { id: "perplexity", label: "Perplexity", url: "https://www.perplexity.ai" },
];

type AiSidebarHeaderProps = {
  activeProviderId: string;
  onSwitchProvider: () => void;
  onReload: () => void;
  onClose: () => void;
};

export default function AiSidebarHeader({
  activeProviderId,
  onSwitchProvider,
  onReload,
  onClose,
}: AiSidebarHeaderProps) {
  const activeProvider =
    AI_PROVIDERS.find((p) => p.id === activeProviderId) ?? AI_PROVIDERS[0];

  const nextProvider =
    AI_PROVIDERS[
      (AI_PROVIDERS.findIndex((p) => p.id === activeProviderId) + 1) %
        AI_PROVIDERS.length
    ];

  return (
    <div className="absolute left-0 top-0 z-10 flex h-10 w-[360px] items-center justify-between gap-1.5 border-b border-r border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3">
      {/* Sol: ikon + mevcut sağlayıcı adı */}
      <div className="flex min-w-0 items-center gap-1.5">
        <Sparkles size={13} className="shrink-0 text-[var(--accent-primary)]" />
        <span className="truncate text-[12px] font-semibold text-[var(--text-primary)]">
          {activeProvider.label}
        </span>
      </div>

      {/* Sağ: değiştir + yenile + kapat */}
      <div className="flex shrink-0 items-center gap-0.5">
        <button
          type="button"
          aria-label={`${nextProvider.label}'e geç`}
          title={`Değiştir → ${nextProvider.label}`}
          onClick={onSwitchProvider}
          className="flex h-6 items-center gap-1 rounded-md px-1.5 text-[11px] font-medium text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
        >
          <ArrowLeftRight size={11} />
          <span>Değiştir</span>
        </button>

        <button
          type="button"
          aria-label="AI panelini yenile"
          title="Yenile"
          onClick={onReload}
          className="flex h-6 w-6 items-center justify-center rounded-md text-[var(--text-muted)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
        >
          <RotateCw size={12} />
        </button>

        <button
          type="button"
          aria-label="AI panelini kapat"
          title="Kapat (Alt+G)"
          onClick={onClose}
          className="flex h-6 w-6 items-center justify-center rounded-md text-[var(--text-muted)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
        >
          <X size={13} />
        </button>
      </div>
    </div>
  );
}
