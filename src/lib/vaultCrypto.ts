export type DerivedVaultKeys = {
  encryptionKey: CryptoKey;
  authHash: string;
  saltBase64: string;
};

function bytesToBase64(bytes: Uint8Array): string {
  let binary = "";
  for (let index = 0; index < bytes.length; index += 1) {
    binary += String.fromCharCode(bytes[index]);
  }
  return btoa(binary);
}

function base64ToBytes(value: string): Uint8Array {
  const binary = atob(value);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index);
  }
  return bytes;
}

function asArrayBuffer(bytes: Uint8Array): ArrayBuffer {
  const copy = new Uint8Array(bytes.byteLength);
  copy.set(bytes);
  return copy.buffer;
}

export async function deriveKeys(
  username: string,
  masterPassword: string,
  saltBase64?: string,
): Promise<DerivedVaultKeys> {
  if (!username.trim() || !masterPassword) throw new Error("Kullanıcı adı ve master şifre gerekli.");

  const salt = saltBase64 ? base64ToBytes(saltBase64) : crypto.getRandomValues(new Uint8Array(16));
  if (salt.length !== 16) throw new Error("Geçersiz kasa salt değeri.");

  const encoder = new TextEncoder();
  const passwordKey = await crypto.subtle.importKey(
    "raw",
    asArrayBuffer(encoder.encode(`${username.trim()}:${masterPassword}`)),
    "PBKDF2",
    false,
    ["deriveBits"],
  );
  const bits = await crypto.subtle.deriveBits(
    {
      name: "PBKDF2",
      hash: "SHA-256",
      salt: asArrayBuffer(salt),
      iterations: 310_000,
    },
    passwordKey,
    512,
  );
  const material = new Uint8Array(bits);
  const encryptionKey = await crypto.subtle.importKey(
    "raw",
    asArrayBuffer(material.slice(0, 32)),
    { name: "AES-GCM", length: 256 },
    false,
    ["encrypt", "decrypt"],
  );

  return {
    encryptionKey,
    authHash: bytesToBase64(material.slice(32, 64)),
    saltBase64: bytesToBase64(salt),
  };
}

export async function encryptData(
  plainObjectOrText: unknown,
  encryptionKey: CryptoKey,
): Promise<{ ciphertextBase64: string; ivBase64: string }> {
  const encoder = new TextEncoder();
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const plaintext =
    typeof plainObjectOrText === "string"
      ? plainObjectOrText
      : JSON.stringify(plainObjectOrText);
  const ciphertext = await crypto.subtle.encrypt(
    { name: "AES-GCM", iv: asArrayBuffer(iv) },
    encryptionKey,
    asArrayBuffer(encoder.encode(plaintext)),
  );
  return {
    ciphertextBase64: bytesToBase64(new Uint8Array(ciphertext)),
    ivBase64: bytesToBase64(iv),
  };
}

export async function decryptData<T>(
  ciphertextBase64: string,
  ivBase64: string,
  encryptionKey: CryptoKey,
): Promise<T> {
  const plaintext = await crypto.subtle.decrypt(
    { name: "AES-GCM", iv: asArrayBuffer(base64ToBytes(ivBase64)) },
    encryptionKey,
    asArrayBuffer(base64ToBytes(ciphertextBase64)),
  );
  const text = new TextDecoder().decode(plaintext);
  try {
    return JSON.parse(text) as T;
  } catch {
    return text as T;
  }
}
