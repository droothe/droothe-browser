import { RotateCw, Sparkles, X } from "lucide-react";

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
  onSelectProvider: (provider: AiProvider) => void;
  onReload: () => void;
  onClose: () => void;
};

export default function AiSidebarHeader({
  activeProviderId,
  onSelectProvider,
  onReload,
  onClose,
}: AiSidebarHeaderProps) {
  return (
    <div className="absolute left-0 top-0 z-10 flex h-10 w-[360px] items-center justify-between gap-1.5 border-b border-r border-[var(--border-subtle)] bg-[var(--bg-surface)] px-2">
      <div className="flex min-w-0 flex-1 items-center gap-1 overflow-x-auto">
        <Sparkles size={13} className="mr-0.5 shrink-0 text-[var(--accent-primary)]" />
        {AI_PROVIDERS.map((provider) => {
          const active = provider.id === activeProviderId;
          return (
            <button
              key={provider.id}
              type="button"
              onClick={() => onSelectProvider(provider)}
              className={`shrink-0 rounded-md px-2 py-1 text-[11px] font-medium transition-colors ${
                active
                  ? "bg-[var(--accent-primary)] text-white"
                  : "text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
              }`}
            >
              {provider.label}
            </button>
          );
        })}
      </div>
      <div className="flex shrink-0 items-center gap-0.5">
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
