import { Download, Lock, ShieldCheck, X } from "lucide-react";
import { FormEvent, useState } from "react";
import { useVault } from "../lib/vaultContext";

type VaultModalProps = {
  open: boolean;
  onClose: () => void;
  onOpenImport?: () => void;
  onError: (message: string) => void;
};

export default function VaultModal({ open, onClose, onOpenImport, onError }: VaultModalProps) {
  const { session, lastBackupAt, login, lock, backupNow } = useVault();
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [busy, setBusy] = useState(false);

  if (!open) return null;

  async function handleSubmit(event: FormEvent) {
    event.preventDefault();
    setBusy(true);
    try {
      await login(username, password);
      setPassword("");
    } catch (reason) {
      onError(String(reason));
    } finally {
      setBusy(false);
    }
  }

  async function handleBackup() {
    setBusy(true);
    try {
      await backupNow();
    } catch (reason) {
      onError(String(reason));
    } finally {
      setBusy(false);
    }
  }

  return (
    <div className="absolute inset-0 z-50 flex items-center justify-center bg-black/35 backdrop-blur-sm" role="dialog" aria-modal="true">
      <section className="w-[340px] rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-surface)] p-5 shadow-2xl">
        <header className="mb-4 flex items-center justify-between">
          <div className="flex items-center gap-2">
            <ShieldCheck size={18} className="text-[var(--accent-primary)]" />
            <h2 className="text-sm font-semibold">Zero-Knowledge Kasa</h2>
          </div>
          <button type="button" aria-label="Kapat" onClick={onClose} className="flex h-7 w-7 items-center justify-center rounded-md text-[var(--text-muted)] hover:bg-[var(--bg-hover)]">
            <X size={16} />
          </button>
        </header>

        {!session ? (
          <form onSubmit={handleSubmit} className="space-y-3">
            <input
              value={username}
              onChange={(event) => setUsername(event.target.value)}
              placeholder="Kullanıcı Adı"
              autoComplete="username"
              className="h-10 w-full rounded-lg border border-[var(--border-subtle)] bg-transparent px-3 text-sm outline-none focus:border-[var(--accent-primary)]"
            />
            <input
              type="password"
              value={password}
              onChange={(event) => setPassword(event.target.value)}
              placeholder="Master Şifre"
              autoComplete="current-password"
              className="h-10 w-full rounded-lg border border-[var(--border-subtle)] bg-transparent px-3 text-sm outline-none focus:border-[var(--accent-primary)]"
            />
            <button type="submit" disabled={busy} className="h-10 w-full rounded-lg bg-[var(--accent-primary)] text-sm font-semibold text-white disabled:opacity-60">
              {busy ? "Açılıyor..." : "Kasa Girişi / Oluştur"}
            </button>
          </form>
        ) : (
          <div className="space-y-3">
            <div className="rounded-lg border border-emerald-500/20 bg-emerald-500/10 px-3 py-2">
              <div className="text-sm font-medium text-emerald-400">Senkronize Edildi</div>
              <div className="mt-1 text-xs text-[var(--text-muted)]">
                Son yedekleme: {lastBackupAt ? new Date(lastBackupAt).toLocaleString() : "Henüz yok"}
              </div>
            </div>
            <button type="button" disabled={busy} onClick={() => void handleBackup()} className="h-10 w-full rounded-lg border border-[var(--border-subtle)] text-sm hover:border-[var(--accent-primary)] disabled:opacity-60">
              Çerezleri ve Kasayı Şimdi Yedekle
            </button>
            <button type="button" onClick={lock} className="flex h-10 w-full items-center justify-center gap-2 rounded-lg text-sm text-[var(--text-secondary)] hover:bg-[var(--bg-hover)]">
              <Lock size={14} /> Kasayı Kilitle
            </button>
          </div>
        )}
        {onOpenImport && (
          <div className="mt-4 border-t border-[var(--border-subtle)] pt-3">
            <button
              type="button"
              onClick={() => {
                onClose();
                onOpenImport();
              }}
              className="flex h-9 w-full items-center justify-center gap-2 rounded-lg border border-[var(--border-subtle)] text-xs text-[var(--text-secondary)] hover:border-[var(--accent-primary)] hover:text-[var(--text-primary)]"
            >
              <Download size={13} /> Başka Tarayıcıdan Veri Aktar
            </button>
          </div>
        )}
      </section>
    </div>
  );
}
