import { mutation, query } from "./_generated/server";
import { v } from "convex/values";

export const getScratchpad = query({
  args: { username: v.string(), authHash: v.string() },
  returns: v.union(
    v.object({
      username: v.string(),
      encryptedContent: v.string(),
      iv: v.string(),
      updatedAt: v.number(),
    }),
    v.null(),
  ),
  handler: async (ctx, args) => {
    const vault = await ctx.db
      .query("vaults")
      .withIndex("by_username", (q) => q.eq("username", args.username))
      .unique();
    if (!vault || vault.authHash !== args.authHash) throw new Error("Kasa doğrulanamadı.");
    return await ctx.db
      .query("scratchpads")
      .withIndex("by_username", (q) => q.eq("username", args.username))
      .unique();
  },
});

export const updateScratchpad = mutation({
  args: {
    username: v.string(),
    authHash: v.string(),
    encryptedContent: v.string(),
    iv: v.string(),
  },
  returns: v.number(),
  handler: async (ctx, args) => {
    const vault = await ctx.db
      .query("vaults")
      .withIndex("by_username", (q) => q.eq("username", args.username))
      .unique();
    if (!vault || vault.authHash !== args.authHash) throw new Error("Kasa doğrulanamadı.");

    const now = Date.now();
    const existing = await ctx.db
      .query("scratchpads")
      .withIndex("by_username", (q) => q.eq("username", args.username))
      .unique();
    if (existing) {
      await ctx.db.patch(existing._id, {
        encryptedContent: args.encryptedContent,
        iv: args.iv,
        updatedAt: now,
      });
    } else {
      await ctx.db.insert("scratchpads", {
        username: args.username,
        encryptedContent: args.encryptedContent,
        iv: args.iv,
        updatedAt: now,
      });
    }
    return now;
  },
});
