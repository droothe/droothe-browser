import { defineSchema, defineTable } from "convex/server";
import { v } from "convex/values";

export default defineSchema({
  vaults: defineTable({
    username: v.string(),
    authHash: v.string(),
    salt: v.string(),
    iv: v.string(),
    encryptedBlob: v.string(),
    updatedAt: v.number(),
  }).index("by_username", ["username"]),

  scratchpads: defineTable({
    username: v.string(),
    encryptedContent: v.string(),
    iv: v.string(),
    updatedAt: v.number(),
  }).index("by_username", ["username"]),
});
