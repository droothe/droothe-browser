import { Check, Clipboard, Pencil, RotateCcw, StickyNote, Trash2, Type, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useMutation, useQuery } from "convex/react";
import { api } from "../../convex/_generated/api";
import { decryptData, encryptData } from "../lib/vaultCrypto";
import { useVault } from "../lib/vaultContext";

interface Stroke {
  id: string;
  points: { x: number; y: number }[];
  color: string;
  width: number;
}

interface TextNode {
  id: string;
  x: number;
  y: number;
  text: string;
}

interface ScratchpadScene {
  strokes: Stroke[];
  textNodes: TextNode[];
  quickText: string;
}

type Tool = "text" | "draw";
type SaveStatus = "saving" | "saved" | "error";

type ScratchpadDrawerProps = {
  open: boolean;
  rightOffset?: number;
  currentPage: { title: string; url: string } | null;
  onClose: () => void;
  onError: (message: string) => void;
};

const STORAGE_KEY = "droothe_scratchpad_scene";
const EMPTY_SCENE: ScratchpadScene = { strokes: [], textNodes: [], quickText: "" };
const COLORS = ["#ffffff", "#f87171", "#60a5fa", "#34d399"];

function isScene(value: unknown): value is ScratchpadScene {
  if (!value || typeof value !== "object") return false;
  const scene = value as Partial<ScratchpadScene>;
  return Array.isArray(scene.strokes) && Array.isArray(scene.textNodes) && typeof scene.quickText === "string";
}

export default function ScratchpadDrawer({
  open,
  rightOffset = 0,
  currentPage,
  onClose,
  onError,
}: ScratchpadDrawerProps) {
  const { session } = useVault();
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const frameRef = useRef<number | null>(null);
  const drawingRef = useRef(false);
  const currentStrokeRef = useRef<Stroke | null>(null);
  const historyRef = useRef<ScratchpadScene[]>([]);
  const [scene, setScene] = useState<ScratchpadScene>(EMPTY_SCENE);
  const [tool, setTool] = useState<Tool>("text");
  const [color, setColor] = useState(COLORS[0]);
  const [width, setWidth] = useState(3);
  const [saveStatus, setSaveStatus] = useState<SaveStatus>("saved");
  const [copied, setCopied] = useState(false);
  const updateScratchpad = useMutation(api.scratchpad.updateScratchpad);
  const remote = useQuery(
    api.scratchpad.getScratchpad,
    session ? { username: session.username, authHash: session.authHash } : "skip",
  );

  useEffect(() => {
    try {
      const saved = window.localStorage.getItem(STORAGE_KEY);
      if (saved) {
        const parsed: unknown = JSON.parse(saved);
        if (isScene(parsed)) setScene(parsed);
      }
    } catch (reason) {
      onError(`Scratchpad yüklenemedi: ${String(reason)}`);
    }
  }, [onError]);

  useEffect(() => {
    if (!remote || !session || !remote.encryptedContent) return;
    let cancelled = false;
    void decryptData<ScratchpadScene>(remote.encryptedContent, remote.iv, session.encryptionKey)
      .then((sceneValue) => {
        if (!cancelled && isScene(sceneValue)) setScene(sceneValue);
      })
      .catch((reason) => onError(`Bulut scratchpad çözülemedi: ${String(reason)}`));
    return () => {
      cancelled = true;
    };
  }, [remote, session, onError]);

  useEffect(() => {
    try {
      window.localStorage.setItem(STORAGE_KEY, JSON.stringify(scene));
    } catch (reason) {
      onError(`Scratchpad kaydedilemedi: ${String(reason)}`);
    }

    if (!session) {
      setSaveStatus("saved");
      return;
    }

    setSaveStatus("saving");
    const timer = window.setTimeout(() => {
      void (async () => {
        try {
          const encrypted = await encryptData(scene, session.encryptionKey);
          await updateScratchpad({
            username: session.username,
            authHash: session.authHash,
            encryptedContent: encrypted.ciphertextBase64,
            iv: encrypted.ivBase64,
          });
          setSaveStatus("saved");
        } catch (reason) {
          setSaveStatus("error");
          onError(`Scratchpad buluta gönderilemedi: ${String(reason)}`);
        }
      })();
    }, 400);
    return () => window.clearTimeout(timer);
  }, [scene, session, updateScratchpad, onError]);

  function redraw(nextScene = scene) {
    if (frameRef.current !== null) cancelAnimationFrame(frameRef.current);
    frameRef.current = requestAnimationFrame(() => {
      const canvas = canvasRef.current;
      if (!canvas) return;
      const rect = canvas.getBoundingClientRect();
      const dpr = window.devicePixelRatio || 1;
      if (canvas.width !== Math.floor(rect.width * dpr) || canvas.height !== Math.floor(rect.height * dpr)) {
        canvas.width = Math.floor(rect.width * dpr);
        canvas.height = Math.floor(rect.height * dpr);
      }
      const context = canvas.getContext("2d");
      if (!context) return;
      context.setTransform(dpr, 0, 0, dpr, 0, 0);
      context.clearRect(0, 0, rect.width, rect.height);
      context.lineCap = "round";
      context.lineJoin = "round";
      for (const stroke of nextScene.strokes) {
        if (!stroke.points.length) continue;
        context.beginPath();
        context.strokeStyle = stroke.color;
        context.lineWidth = stroke.width;
        context.moveTo(stroke.points[0].x, stroke.points[0].y);
        for (let index = 1; index < stroke.points.length; index += 1) {
          context.lineTo(stroke.points[index].x, stroke.points[index].y);
        }
        context.stroke();
      }
      context.fillStyle = "#e7e7ea";
      context.font = "14px Inter, system-ui, sans-serif";
      for (const node of nextScene.textNodes) {
        const lines = node.text.split("\n");
        lines.forEach((line, index) => context.fillText(line, node.x, node.y + index * 18));
      }
    });
  }

  useEffect(() => redraw(scene), [scene, open, tool]);

  function pointFromEvent(event: React.PointerEvent<HTMLCanvasElement>) {
    const rect = event.currentTarget.getBoundingClientRect();
    return { x: event.clientX - rect.left, y: event.clientY - rect.top };
  }

  function pushHistory() {
    historyRef.current = [...historyRef.current.slice(-19), scene];
  }

  function updateScene(updater: (current: ScratchpadScene) => ScratchpadScene) {
    setScene((current) => updater(current));
  }

  function handlePointerDown(event: React.PointerEvent<HTMLCanvasElement>) {
    event.currentTarget.setPointerCapture(event.pointerId);
    const point = pointFromEvent(event);
    pushHistory();
    drawingRef.current = true;
    currentStrokeRef.current = {
      id: crypto.randomUUID(),
      points: [point],
      color,
      width,
    };
  }

  function handlePointerMove(event: React.PointerEvent<HTMLCanvasElement>) {
    if (!drawingRef.current || !currentStrokeRef.current) return;
    const point = pointFromEvent(event);
    currentStrokeRef.current.points.push(point);
    redraw({
      ...scene,
      strokes: [...scene.strokes.filter((stroke) => stroke.id !== currentStrokeRef.current?.id), currentStrokeRef.current],
    });
  }

  function handlePointerUp() {
    if (!drawingRef.current || !currentStrokeRef.current) return;
    drawingRef.current = false;
    const stroke = currentStrokeRef.current;
    currentStrokeRef.current = null;
    updateScene((current) => ({ ...current, strokes: [...current.strokes, stroke] }));
  }

  async function pasteText() {
    try {
      const text = await navigator.clipboard.readText();
      if (!text) return;
      pushHistory();
      updateScene((current) => ({
        ...current,
        textNodes: [
          ...current.textNodes,
          { id: crypto.randomUUID(), x: 24, y: 24 + current.textNodes.length * 24, text },
        ],
      }));
    } catch (reason) {
      onError(`Pano okunamadı: ${String(reason)}`);
    }
  }

  function addCurrentPage() {
    if (!currentPage) return;
    pushHistory();
    updateScene((current) => ({
      ...current,
      textNodes: [
        ...current.textNodes,
        { id: crypto.randomUUID(), x: 24, y: 24 + current.textNodes.length * 24, text: `[${currentPage.title}](${currentPage.url})` },
      ],
    }));
  }

  function undo() {
    const previous = historyRef.current.pop();
    if (previous) setScene(previous);
  }

  function clearScratchpad() {
    if (scene.strokes.length === 0 && scene.textNodes.length === 0 && !scene.quickText) return;
    pushHistory();
    setScene(EMPTY_SCENE);
  }

  async function copyAll() {
    try {
      await navigator.clipboard.writeText(
        [scene.quickText, ...scene.textNodes.map((node) => node.text)].filter(Boolean).join("\n"),
      );
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1600);
    } catch (reason) {
      onError(`Kopyalanamadı: ${String(reason)}`);
    }
  }

  return (
    <aside
      aria-label="Hibrit Scratchpad"
      style={{ right: rightOffset }}
      className={`absolute bottom-0 top-[84px] z-30 flex w-[360px] flex-col border-l border-[var(--border-subtle)] bg-[var(--bg-surface)] shadow-2xl ${
        open ? "scratchpad-drawer--enter" : "scratchpad-drawer--exit"
      }`}
    >
      <header className="flex items-center justify-between border-b border-[var(--border-subtle)] px-3 py-2">
        <div className="flex items-center gap-2">
          <StickyNote size={16} className="text-[var(--accent-primary)]" />
          <h2 className="text-sm font-semibold">Scratchpad</h2>
          <kbd className="rounded border border-[var(--border-subtle)] px-1.5 py-0.5 font-mono text-[10px] text-[var(--text-muted)]">"</kbd>
        </div>
        <div className="flex items-center gap-1">
          <button type="button" title="Temizle" aria-label="Scratchpad'i temizle" onClick={clearScratchpad} disabled={scene.strokes.length === 0 && scene.textNodes.length === 0 && !scene.quickText} className="flex h-7 items-center gap-1 rounded-md px-2 text-xs text-[var(--text-muted)] hover:bg-[var(--bg-hover)] disabled:opacity-40">
            <Trash2 size={14} />Temizle
          </button>
          <button type="button" aria-label="Close scratchpad" onClick={onClose} className="flex h-7 w-7 items-center justify-center rounded-md text-[var(--text-muted)] hover:bg-[var(--bg-hover)]">
            <X size={16} />
          </button>
        </div>
      </header>

      <div className="flex items-center gap-1 border-b border-[var(--border-subtle)] px-2 py-2">
        <button type="button" onClick={() => setTool("text")} className={`flex h-8 items-center gap-1 rounded-md px-2 text-xs ${tool === "text" ? "bg-[var(--accent-primary)] text-white" : "hover:bg-[var(--bg-hover)]"}`}><Type size={14} />Metin</button>
        <button type="button" onClick={() => setTool("draw")} className={`flex h-8 items-center gap-1 rounded-md px-2 text-xs ${tool === "draw" ? "bg-[var(--accent-primary)] text-white" : "hover:bg-[var(--bg-hover)]"}`}><Pencil size={14} />Kalem</button>
        <button type="button" onClick={pasteText} className="ml-auto flex h-8 items-center gap-1 rounded-md px-2 text-xs hover:bg-[var(--bg-hover)]"><Clipboard size={14} />Yapıştır</button>
      </div>

      {tool === "draw" && (
        <div className="flex items-center gap-2 border-b border-[var(--border-subtle)] px-3 py-2">
          {COLORS.map((item) => (
            <button key={item} type="button" aria-label={`Renk ${item}`} onClick={() => setColor(item)} className={`h-5 w-5 rounded-full border ${color === item ? "border-white ring-2 ring-[var(--accent-primary)]" : "border-white/20"}`} style={{ background: item }} />
          ))}
          <button type="button" onClick={() => setWidth(width === 3 ? 8 : 3)} className="ml-1 rounded-md border border-[var(--border-subtle)] px-2 py-1 text-[11px]">{width === 3 ? "İnce" : "Kalın"}</button>
          <button type="button" title="Geri al" onClick={undo} className="ml-auto flex h-7 w-7 items-center justify-center rounded-md hover:bg-[var(--bg-hover)]"><RotateCcw size={14} /></button>
        </div>
      )}

      {tool === "draw" ? (
        <div className="relative min-h-[240px] flex-1">
          <canvas
            ref={canvasRef}
            onPointerDown={handlePointerDown}
            onPointerMove={handlePointerMove}
            onPointerUp={handlePointerUp}
            onPointerCancel={handlePointerUp}
            className="h-full w-full touch-none cursor-crosshair"
          />
          {scene.strokes.length === 0 && scene.textNodes.length === 0 && (
            <div className="pointer-events-none absolute inset-0 flex items-center justify-center text-xs text-[var(--text-muted)]">
              Kalemle çizime başla
            </div>
          )}
        </div>
      ) : (
        <div className="flex min-h-[240px] flex-1 flex-col gap-3 overflow-y-auto p-3">
          {scene.textNodes.map((node) => (
            <textarea
              key={node.id}
              aria-label="Scratchpad metni"
              value={node.text}
              onChange={(event) => {
                const text = event.target.value;
                updateScene((current) => ({
                  ...current,
                  textNodes: current.textNodes.map((item) =>
                    item.id === node.id ? { ...item, text } : item,
                  ),
                }));
              }}
              className="min-h-16 w-full resize-y rounded-md border border-[var(--border-subtle)] bg-transparent px-2 py-1.5 text-sm outline-none focus:border-[var(--accent-primary)]"
            />
          ))}
          <textarea
            value={scene.quickText}
            onChange={(event) => setScene((current) => ({ ...current, quickText: event.target.value }))}
            onKeyDown={(event) => {
              if (event.key === "Escape") onClose();
            }}
            placeholder="Metin yaz veya yapıştır..."
            aria-label="Scratchpad metni"
            className="min-h-24 w-full flex-1 resize-y rounded-md border border-[var(--border-subtle)] bg-transparent px-2 py-1.5 text-sm outline-none focus:border-[var(--accent-primary)]"
          />
        </div>
      )}

      <footer className="flex items-center justify-between border-t border-[var(--border-subtle)] px-3 py-2 text-[11px] text-[var(--text-muted)]">
        <button type="button" onClick={addCurrentPage} disabled={!currentPage} className="hover:text-[var(--text-primary)] disabled:opacity-40">+ Sayfayı ekle</button>
        <button type="button" onClick={() => void copyAll()} className="flex items-center gap-1 hover:text-[var(--text-primary)]">
          {copied ? <Check size={12} /> : <Clipboard size={12} />}{copied ? "Kopyalandı" : "Kopyala"}
        </button>
        <span>{saveStatus === "saving" ? "Kaydediliyor..." : saveStatus === "error" ? "Hata" : "Kaydedildi"}</span>
      </footer>
    </aside>
  );
}
