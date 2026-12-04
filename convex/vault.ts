import { mutation, query } from "./_generated/server";
import { v } from "convex/values";

export const registerOrLoginVault = mutation({
  args: { username: v.string(), authHash: v.string(), salt: v.optional(v.string()) },
  returns: v.object({
    username: v.string(),
    authHash: v.string(),
    salt: v.string(),
    iv: v.string(),
    encryptedBlob: v.string(),
    updatedAt: v.number(),
  }),
  handler: async (ctx, args) => {
    const username = args.username.trim();
    if (!username) throw new Error("Kullanıcı adı gerekli.");

    const existing = await ctx.db
      .query("vaults")
      .withIndex("by_username", (q) => q.eq("username", username))
      .unique();

    if (existing) {
      if (existing.authHash !== args.authHash) throw new Error("Master şifre yanlış.");
      return {
        username: existing.username,
        authHash: existing.authHash,
        salt: existing.salt,
        iv: existing.iv,
        encryptedBlob: existing.encryptedBlob,
        updatedAt: existing.updatedAt,
      };
    }

    if (!args.salt) throw new Error("Yeni kasa için salt gerekli.");
    const now = Date.now();
    await ctx.db.insert("vaults", {
      username,
      authHash: args.authHash,
      salt: args.salt,
      iv: "",
      encryptedBlob: "",
      updatedAt: now,
    });
    return {
      username,
      authHash: args.authHash,
      salt: args.salt,
      iv: "",
      encryptedBlob: "",
      updatedAt: now,
    };
  },
});

export const getVaultSalt = query({
  args: { username: v.string() },
  returns: v.union(v.string(), v.null()),
  handler: async (ctx, args) => {
    const vault = await ctx.db
      .query("vaults")
      .withIndex("by_username", (q) => q.eq("username", args.username.trim()))
      .unique();
    return vault?.salt ?? null;
  },
});

export const syncVault = mutation({
  args: {
    username: v.string(),
    authHash: v.string(),
    encryptedBlob: v.string(),
    iv: v.string(),
  },
  returns: v.null(),
  handler: async (ctx, args) => {
    const vault = await ctx.db
      .query("vaults")
      .withIndex("by_username", (q) => q.eq("username", args.username))
      .unique();
    if (!vault || vault.authHash !== args.authHash) throw new Error("Kasa doğrulanamadı.");
    await ctx.db.patch(vault._id, {
      encryptedBlob: args.encryptedBlob,
      iv: args.iv,
      updatedAt: Date.now(),
    });
    return null;
  },
});
