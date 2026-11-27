import { createContext, ReactNode, useContext, useEffect, useMemo, useState } from "react";
import { useConvex, useMutation } from "convex/react";
import { api } from "../../convex/_generated/api";
import { deriveKeys } from "./vaultCrypto";

export type SerializableCookie = {
  name: string;
  value: string;
  domain: string;
  path: string;
  secure: boolean;
  httpOnly: boolean;
  sameSite: "Strict" | "Lax" | "None";
  expires: number | null;
};

type VaultSession = {
  username: string;
  authHash: string;
  salt: string;
  encryptionKey: CryptoKey;
};

type VaultContextValue = {
  session: VaultSession | null;
  lastBackupAt: number | null;
  login: (username: string, password: string) => Promise<void>;
  lock: () => void;
  backupNow: () => Promise<void>;
};

const VaultContext = createContext<VaultContextValue | null>(null);
const LOCAL_VAULT_SESSION = "droothe_vault_session";

export function VaultProvider({ children }: { children: ReactNode }) {
  const [session, setSession] = useState<VaultSession | null>(null);
  const [lastBackupAt, setLastBackupAt] = useState<number | null>(null);
  const convex = useConvex();
  const registerOrLoginVault = useMutation(api.vault.registerOrLoginVault);
  const syncVault = useMutation(api.vault.syncVault);

  useEffect(() => {
    const saved = window.localStorage.getItem(LOCAL_VAULT_SESSION);
    if (saved) setLastBackupAt(Number(saved) || null);
  }, []);

  useEffect(() => {
    if (!session) return;
    const timer = window.setInterval(() => {
      void backupNow().catch(() => undefined);
    }, 5 * 60 * 1000);
    return () => window.clearInterval(timer);
  }, [session]);

  async function login(username: string, password: string) {
    const existingSalt = await convex.query(api.vault.getVaultSalt, { username: username.trim() });
    const keys = existingSalt
      ? await deriveKeys(username, password, existingSalt)
      : await deriveKeys(username, password);

    const vault = await registerOrLoginVault({
      username: username.trim(),
      authHash: keys.authHash,
      salt: keys.saltBase64,
    });
    if (vault.salt !== keys.saltBase64) throw new Error("Bu cihazın kasa salt değeri uyuşmuyor.");

    const authenticatedKeys = await deriveKeys(username, password, vault.salt);
    setSession({
      username: username.trim(),
      authHash: vault.authHash,
      salt: vault.salt,
      encryptionKey: authenticatedKeys.encryptionKey,
    });

    if (vault.encryptedBlob && vault.iv) {
      const { decryptData } = await import("./vaultCrypto");
      const blob = await decryptData<{
        cookies: SerializableCookie[];
        passwords: unknown;
        settings: unknown;
        bookmarks: unknown;
      }>(vault.encryptedBlob, vault.iv, authenticatedKeys.encryptionKey);
      await import("@tauri-apps/api/core").then(({ invoke }) =>
        invoke("import_all_cookies", { cookies: blob.cookies ?? [] }),
      );
      window.localStorage.setItem("droothe_vault_restored", JSON.stringify({
        passwords: blob.passwords,
        settings: blob.settings,
        bookmarks: blob.bookmarks,
      }));
    }

    setLastBackupAt(vault.updatedAt);
  }

  function lock() {
    setSession(null);
  }

  async function backupNow() {
    if (!session) throw new Error("Kasa kilitli.");
    const { invoke } = await import("@tauri-apps/api/core");
    const { encryptData } = await import("./vaultCrypto");
    const cookies = await invoke<SerializableCookie[]>("export_all_cookies");
    const restored = JSON.parse(window.localStorage.getItem("droothe_vault_restored") ?? "{}") as Record<string, unknown>;
    const payload = await encryptData(
      {
        cookies,
        passwords: restored.passwords ?? {},
        settings: restored.settings ?? {},
        bookmarks: restored.bookmarks ?? {},
      },
      session.encryptionKey,
    );
    await syncVault({
      username: session.username,
      authHash: session.authHash,
      encryptedBlob: payload.ciphertextBase64,
      iv: payload.ivBase64,
    });
    const now = Date.now();
    setLastBackupAt(now);
    window.localStorage.setItem(LOCAL_VAULT_SESSION, String(now));
  }

  const value = useMemo(
    () => ({ session, lastBackupAt, login, lock, backupNow }),
    [session, lastBackupAt],
  );
  return <VaultContext.Provider value={value}>{children}</VaultContext.Provider>;
}

export function VaultFallbackProvider({ children }: { children: ReactNode }) {
  const value = useMemo<VaultContextValue>(
    () => ({
      session: null,
      lastBackupAt: null,
      login: async () => {
        throw new Error("Convex bağlantısı için VITE_CONVEX_URL tanımlı olmalı.");
      },
      lock: () => undefined,
      backupNow: async () => {
        throw new Error("Convex bağlantısı için VITE_CONVEX_URL tanımlı olmalı.");
      },
    }),
    [],
  );
  return <VaultContext.Provider value={value}>{children}</VaultContext.Provider>;
}

export function useVault() {
  const value = useContext(VaultContext);
  if (!value) throw new Error("VaultProvider bulunamadı.");
  return value;
}
