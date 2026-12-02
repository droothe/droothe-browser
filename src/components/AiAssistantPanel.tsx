import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Clipboard, LoaderCircle, MessageSquarePlus, Settings2, Sparkles, X } from "lucide-react";
import { FormEvent, useEffect, useRef, useState } from "react";

type ProviderId = "openai" | "anthropic" | "gemini" | "ollama";
type Message = { role: "user" | "assistant"; content: string };
type AssistantSettings = {
  providerId: ProviderId;
  model: string;
  endpoint: string;
};
type PageContextResult = { requestId: string; text: string };

const STORAGE_KEY = "droothe_ai_assistant_settings";
const PANEL_WIDTH = 360;
const DEFAULT_SETTINGS: AssistantSettings = {
  providerId: "openai",
  model: "gpt-4o-mini",
  endpoint: "http://localhost:11434",
};
const PROVIDERS: { id: ProviderId; label: string; model: string }[] = [
  { id: "openai", label: "OpenAI", model: "gpt-4o-mini" },
  { id: "anthropic", label: "Anthropic", model: "claude-sonnet-4-5" },
  { id: "gemini", label: "Gemini", model: "gemini-3.8-flash" },
  { id: "ollama", label: "Ollama (local)", model: "llama3.2" },
];
const MODEL_OPTIONS: Record<ProviderId, string[]> = {
  openai: ["gpt-4o-mini", "gpt-4.1-mini", "gpt-4.1"],
  anthropic: ["claude-sonnet-4-5", "claude-haiku-4-5", "claude-opus-4-1"],
  gemini: ["gemini-3.8-flash", "gemini-2.5-flash", "gemini-2.5-pro", "gemini-2.0-flash"],
  ollama: ["llama3.2", "qwen2.5", "mistral", "deepseek-r1"],
};

function isProviderId(value: unknown): value is ProviderId {
  return PROVIDERS.some((provider) => provider.id === value);
}

function renderInline(text: string, keyPrefix: string) {
  const parts = text.split(/(`[^`]+`|\*\*[^*]+\*\*|\*[^*]+\*)/g);
  return parts.map((part, index) => {
    const key = `${keyPrefix}-${index}`;
    if (part.startsWith("`") && part.endsWith("`")) {
      return <code key={key} className="rounded bg-black/20 px-1 py-0.5 font-mono text-[0.92em]">{part.slice(1, -1)}</code>;
    }
    if (part.startsWith("**") && part.endsWith("**")) {
      return <strong key={key}>{part.slice(2, -2)}</strong>;
    }
    if (part.startsWith("*") && part.endsWith("*")) {
      return <em key={key}>{part.slice(1, -1)}</em>;
    }
    return part;
  });
}

function MarkdownMessage({ content, onCopyError }: { content: string; onCopyError: (message: string) => void }) {
  const blocks = content.split(/```([^\n]*)\n([\s\S]*?)```/g);
  const rendered: React.ReactNode[] = [];

  for (let index = 0; index < blocks.length; index += 1) {
    if (index % 3 === 1) {
      const language = blocks[index].trim();
      const code = blocks[index + 1] ?? "";
      rendered.push(
        <div key={`code-${index}`} className="my-2 overflow-hidden rounded-lg border border-[var(--border-subtle)] bg-black/25">
          <div className="flex items-center justify-between border-b border-[var(--border-subtle)] px-2.5 py-1 text-[10px] text-[var(--text-muted)]">
            <span>{language || "code"}</span>
            <button
              type="button"
              onClick={() => void navigator.clipboard.writeText(code).catch((reason) => onCopyError(String(reason)))}
              className="rounded p-1 hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
              aria-label="Copy code"
              title="Copy code"
            >
              <Clipboard size={12} />
            </button>
          </div>
          <pre className="overflow-x-auto p-2.5 text-[11px] leading-relaxed"><code>{code}</code></pre>
        </div>,
      );
      index += 1;
      continue;
    }

    const text = blocks[index];
    text.split(/\n{2,}/).forEach((paragraph, paragraphIndex) => {
      if (!paragraph.trim()) return;
      const lines = paragraph.split("\n");
      const heading = /^(#{1,3})\s+(.+)$/.exec(paragraph);
      const isList = lines.every((line) => /^\s*([-*]|\d+\.)\s+/.test(line));
      const items = isList
        ? lines.map((line) => line.replace(/^\s*([-*]|\d+\.)\s+/, ""))
        : [];
      rendered.push(
        heading ? (
          <h3 key={`heading-${index}-${paragraphIndex}`} className="my-1 font-semibold">
            {renderInline(heading[2], `heading-${index}-${paragraphIndex}`)}
          </h3>
        ) : isList ? (
          <ul key={`list-${index}-${paragraphIndex}`} className="my-1 list-disc space-y-0.5 pl-4">
            {items.map((item, itemIndex) => <li key={itemIndex}>{renderInline(item, `list-${index}-${itemIndex}`)}</li>)}
          </ul>
        ) : (
          <p key={`paragraph-${index}-${paragraphIndex}`} className="my-1 whitespace-pre-wrap">
            {lines.map((line, lineIndex) => (
              <span key={lineIndex}>
                {lineIndex > 0 && <br />}
                {renderInline(line, `line-${index}-${paragraphIndex}-${lineIndex}`)}
              </span>
            ))}
          </p>
        ),
      );
    });
  }

  return <div className="break-words text-[12px] leading-relaxed">{rendered}</div>;
}

export default function AiAssistantPanel({
  open,
  activeTabId,
  onClose,
}: {
  open: boolean;
  activeTabId: string | null;
  onClose: () => void;
}) {
  const [settings, setSettings] = useState<AssistantSettings>(DEFAULT_SETTINGS);
  const [messages, setMessages] = useState<Message[]>([]);
  const [draft, setDraft] = useState("");
  const [apiKeyDraft, setApiKeyDraft] = useState("");
  const [hasApiKey, setHasApiKey] = useState(false);
  const [includePageContext, setIncludePageContext] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [sending, setSending] = useState(false);
  const [error, setError] = useState("");
  const scrollRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    try {
      const saved = window.localStorage.getItem(STORAGE_KEY);
      if (saved) {
        const parsed: unknown = JSON.parse(saved);
        if (
          parsed &&
          typeof parsed === "object" &&
          isProviderId((parsed as Partial<AssistantSettings>).providerId) &&
          typeof (parsed as Partial<AssistantSettings>).model === "string" &&
          typeof (parsed as Partial<AssistantSettings>).endpoint === "string"
        ) {
          setSettings(parsed as AssistantSettings);
        } else {
          throw new Error("Saved AI assistant settings have an invalid format.");
        }
      }
    } catch (reason) {
      setError(`Could not load AI settings: ${String(reason)}`);
    }
  }, []);

  useEffect(() => {
    let cancelled = false;
    void invoke<boolean>("ai_has_api_key", { providerId: settings.providerId })
      .then((configured) => {
        if (!cancelled) setHasApiKey(configured);
      })
      .catch((reason) => {
        if (!cancelled) setError(`Could not access the OS credential store: ${String(reason)}`);
      });
    return () => {
      cancelled = true;
    };
  }, [settings.providerId]);

  useEffect(() => {
    if (open) inputRef.current?.focus();
    scrollRef.current?.scrollTo({ top: scrollRef.current.scrollHeight, behavior: "smooth" });
  }, [messages, open, sending]);

  function updateSettings(next: AssistantSettings) {
    setSettings(next);
    try {
      window.localStorage.setItem(STORAGE_KEY, JSON.stringify(next));
    } catch (reason) {
      setError(`Could not save AI settings: ${String(reason)}`);
    }
  }

  async function saveSettings(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    try {
      if (apiKeyDraft.trim()) {
        await invoke("set_ai_api_key", {
          providerId: settings.providerId,
          apiKey: apiKeyDraft.trim(),
        });
        setHasApiKey(true);
        setApiKeyDraft("");
      }
      window.localStorage.setItem(STORAGE_KEY, JSON.stringify(settings));
      setError("");
      setSettingsOpen(false);
    } catch (reason) {
      setError(`Could not save AI settings: ${String(reason)}`);
    }
  }

  async function getPageContext(): Promise<string> {
    if (!activeTabId) throw new Error("There is no active page to include.");
    const requestId = crypto.randomUUID();
    return new Promise<string>((resolve, reject) => {
      let unlisten: (() => void) | undefined;
      const timer = window.setTimeout(() => {
        unlisten?.();
        reject(new Error("Timed out while reading the active page."));
      }, 12000);

      void listen<PageContextResult>("page-context-result", (event) => {
        if (event.payload.requestId !== requestId) return;
        window.clearTimeout(timer);
        unlisten?.();
        resolve(event.payload.text);
      })
        .then((stopListening) => {
          unlisten = stopListening;
          void invoke("extract_active_page_text", { tabId: activeTabId, requestId }).catch((reason) => {
            window.clearTimeout(timer);
            stopListening();
            reject(reason);
          });
        })
        .catch((reason) => {
          window.clearTimeout(timer);
          reject(reason);
        });
    });
  }

  async function sendMessage(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const text = draft.trim();
    if (!text || sending) return;

    setDraft("");
    setError("");
    setSending(true);
    const userMessage: Message = { role: "user", content: text };
    const nextMessages = [...messages, userMessage];
    setMessages(nextMessages);

    try {
      let requestMessages = nextMessages;
      if (includePageContext) {
        const pageText = await getPageContext();
        if (!pageText.trim()) throw new Error("The active page has no readable text.");
        const lastIndex = nextMessages.length - 1;
        requestMessages = nextMessages.map((message, index) =>
          index === lastIndex
            ? {
                ...message,
                content: `${message.content}\n\n--- Current page context ---\n${pageText.slice(0, 20000)}`,
              }
            : message,
        );
      }
      const answer = await invoke<string>("chat_with_ai", {
        providerId: settings.providerId,
        model: settings.model.trim(),
        endpoint: settings.endpoint.trim(),
        messages: requestMessages,
      });
      setMessages((current) => [...current, { role: "assistant", content: answer }]);
    } catch (reason) {
      setError(String(reason));
    } finally {
      setSending(false);
    }
  }

  const selectedProvider = PROVIDERS.find((provider) => provider.id === settings.providerId) ?? PROVIDERS[0];
  const panelStyle = {
    width: PANEL_WIDTH,
    right: 0,
  };

  return (
    <aside
      aria-label="AI Assistant"
      aria-hidden={!open}
      inert={!open}
      style={panelStyle}
      className={`absolute bottom-0 top-0 z-30 flex flex-col border-l border-[var(--border-subtle)] bg-[var(--bg-surface)] shadow-2xl transition-transform duration-200 ${
        open ? "translate-x-0" : "pointer-events-none translate-x-full"
      }`}
    >
      <header className="flex h-11 shrink-0 items-center justify-between border-b border-[var(--border-subtle)] px-3">
        <div className="flex items-center gap-2 text-sm font-semibold">
          <Sparkles size={15} className="text-[var(--accent-primary)]" />
          <span>AI Assistant</span>
          <span className="text-[10px] font-normal text-[var(--text-muted)]">{selectedProvider.label}</span>
        </div>
        <div className="flex items-center gap-1">
          <button type="button" aria-label="New chat" title="New chat" disabled={sending} onClick={() => { setMessages([]); setError(""); }} className="rounded-md p-1.5 text-[var(--text-secondary)] hover:bg-[var(--bg-hover)] disabled:opacity-40">
            <MessageSquarePlus size={15} />
          </button>
          <button type="button" aria-label="AI settings" title="AI settings" aria-expanded={settingsOpen} onClick={() => setSettingsOpen((value) => !value)} className="rounded-md p-1.5 text-[var(--text-secondary)] hover:bg-[var(--bg-hover)]">
            <Settings2 size={15} />
          </button>
          <button type="button" aria-label="Close AI Assistant" title="Close (Ctrl+Shift+A)" onClick={onClose} className="rounded-md p-1.5 text-[var(--text-secondary)] hover:bg-[var(--bg-hover)]">
            <X size={15} />
          </button>
        </div>
      </header>

      {settingsOpen && (
        <form onSubmit={(event) => void saveSettings(event)} className="shrink-0 space-y-2 border-b border-[var(--border-subtle)] bg-[var(--bg-shell)] p-3">
          <label className="block text-[10px] text-[var(--text-secondary)]">
            Provider
            <select
              value={settings.providerId}
                onChange={(event) => {
                  setApiKeyDraft("");
                  setHasApiKey(false);
                const provider = PROVIDERS.find((item) => item.id === event.target.value);
                if (provider) updateSettings({ ...settings, providerId: provider.id, model: provider.model });
              }}
              className="mt-1 h-8 w-full rounded-md border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-2 text-xs text-[var(--text-primary)]"
            >
              {PROVIDERS.map((provider) => <option key={provider.id} value={provider.id}>{provider.label}</option>)}
            </select>
          </label>
          <label className="block text-[10px] text-[var(--text-secondary)]">
            Model
            <input list="droothe-ai-models" value={settings.model} onChange={(event) => updateSettings({ ...settings, model: event.target.value })} className="mt-1 h-8 w-full rounded-md border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-2 text-xs text-[var(--text-primary)]" />
            <datalist id="droothe-ai-models">
              {MODEL_OPTIONS[settings.providerId].map((model) => <option key={model} value={model} />)}
            </datalist>
          </label>
          {settings.providerId === "ollama" && (
            <label className="block text-[10px] text-[var(--text-secondary)]">
              Ollama endpoint
              <input value={settings.endpoint} onChange={(event) => updateSettings({ ...settings, endpoint: event.target.value })} placeholder="http://localhost:11434" className="mt-1 h-8 w-full rounded-md border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-2 text-xs text-[var(--text-primary)]" />
            </label>
          )}
          <label className="block text-[10px] text-[var(--text-secondary)]">
            API key {hasApiKey && <span className="text-emerald-400">(saved in OS credential store)</span>}
            <input type="password" autoComplete="new-password" value={apiKeyDraft} onChange={(event) => setApiKeyDraft(event.target.value)} placeholder={hasApiKey ? "Saved — enter to replace" : "Enter API key"} className="mt-1 h-8 w-full rounded-md border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-2 text-xs text-[var(--text-primary)]" />
          </label>
          <div className="flex justify-end gap-2">
            {hasApiKey && <button type="button" onClick={() => { setApiKeyDraft(""); void invoke("set_ai_api_key", { providerId: settings.providerId, apiKey: "" }).then(() => setHasApiKey(false)).catch((reason) => setError(String(reason))); }} className="mr-auto text-[10px] text-rose-300 hover:text-rose-200">Remove saved key</button>}
            <button type="submit" className="rounded-md bg-[var(--accent-primary)] px-3 py-1.5 text-[10px] font-medium text-white">Save settings</button>
          </div>
        </form>
      )}

      <div ref={scrollRef} className="min-h-0 flex-1 space-y-3 overflow-y-auto p-3">
        {messages.length === 0 && (
          <div className="mt-12 text-center text-xs text-[var(--text-muted)]">
            <Sparkles size={24} className="mx-auto mb-3 text-[var(--accent-primary)]" />
            Ask a question or enable page context to discuss the active tab.
          </div>
        )}
        {messages.map((message, index) => (
          <div key={index} className={`flex ${message.role === "user" ? "justify-end" : "justify-start"}`}>
            <div className={`max-w-[94%] rounded-xl px-3 py-2 ${
              message.role === "user"
                ? "bg-[var(--accent-primary)]/20 text-[var(--text-primary)]"
                : "border border-[var(--border-subtle)] bg-[var(--bg-shell)] text-[var(--text-primary)]"
            }`}>
              <MarkdownMessage content={message.content} onCopyError={(reason) => setError(`Could not copy code: ${reason}`)} />
              {message.role === "assistant" && (
                <button
                  type="button"
                  aria-label="Copy message"
                  title="Copy message"
                  onClick={() => void navigator.clipboard.writeText(message.content).catch((reason) => setError(`Could not copy message: ${String(reason)}`))}
                  className="mt-1 flex items-center gap-1 rounded px-1 py-0.5 text-[9px] text-[var(--text-muted)] hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
                >
                  <Clipboard size={11} /> Copy
                </button>
              )}
            </div>
          </div>
        ))}
        {sending && <div className="flex items-center gap-2 text-[11px] text-[var(--text-muted)]"><LoaderCircle size={13} className="animate-spin" /> Thinking…</div>}
        {error && <p role="alert" className="rounded-md border border-rose-500/30 bg-rose-500/10 px-2 py-1.5 text-[10px] text-rose-300">{error}</p>}
      </div>

      <form onSubmit={(event) => void sendMessage(event)} className="shrink-0 border-t border-[var(--border-subtle)] p-3">
        <label className="mb-2 flex cursor-pointer items-center gap-2 text-[10px] text-[var(--text-secondary)]">
          <input type="checkbox" checked={includePageContext} onChange={(event) => setIncludePageContext(event.target.checked)} />
          Include current page text
        </label>
        <div className="rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-shell)] p-2 focus-within:border-[var(--accent-primary)]">
          <textarea
            ref={inputRef}
            value={draft}
            onChange={(event) => setDraft(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter" && !event.shiftKey) {
                event.preventDefault();
                event.currentTarget.form?.requestSubmit();
              }
            }}
            placeholder="Message the assistant…"
            rows={3}
            maxLength={8000}
            className="w-full resize-none bg-transparent text-xs text-[var(--text-primary)] outline-none placeholder:text-[var(--text-muted)]"
          />
          <div className="flex items-center justify-between text-[9px] text-[var(--text-muted)]">
            <span>{settings.providerId === "ollama" && !hasApiKey ? "Local model" : hasApiKey ? "API key ready" : "Set an API key in settings"}</span>
            <button type="submit" disabled={!draft.trim() || sending} className="rounded-md bg-[var(--accent-primary)] px-2.5 py-1 text-[10px] font-medium text-white disabled:opacity-40">Send</button>
          </div>
        </div>
      </form>
    </aside>
  );
}
