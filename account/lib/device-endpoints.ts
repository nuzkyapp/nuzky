import type { DatabaseSync } from "node:sqlite";
import type { BetterAuthPlugin } from "better-auth";
import { createAuthEndpoint } from "better-auth/api";
import { answer, fields, invalidRequest, isName, limitPerAddress, owner, unauthorized } from "./app-endpoints";
import { deleteDevice, isLocalAddress, listDevices, saveDevice, type Device } from "./devices";

const ID = /^[A-Za-z0-9_-]{8,80}$/;
const KEY = /^[0-9a-f]{64}$/;
const MAX_ADDRESSES = 8;

function readDevice(id: string, body: unknown): Omit<Device, "seenAt"> | null {
  const { name, kind, key, addresses, port } = fields(body);
  if (!ID.test(id) || !isName(name) || (kind !== "computer" && kind !== "phone")) return null;
  if (typeof key !== "string" || !KEY.test(key)) return null;
  if (!Array.isArray(addresses) || addresses.length > MAX_ADDRESSES || !addresses.every(isLocalAddress)) return null;
  if (typeof port !== "number" || !Number.isInteger(port) || port < 0 || port > 65535) return null;
  return { id, name, kind, key, addresses, port };
}

/**
 * The account's devices for the app `clientId`, so a phone finds the computer on the same network: `PUT /devices/<id>`
 * stores or refreshes one, `GET /devices` lists them and `DELETE /devices/<id>` forgets one.
 */
export function devices(database: DatabaseSync, clientId: string) {
  return {
    id: "nuzky-devices",
    endpoints: {
      listDevices: createAuthEndpoint("/devices", { method: "GET", scope: "http" }, async (ctx) => {
        const userId = await owner(ctx, clientId);
        const user = userId && (await ctx.context.internalAdapter.findUserById(userId));
        if (!userId || !user) return unauthorized();
        return answer({ account: { createdAt: user.createdAt.toISOString() }, devices: listDevices(database, userId) });
      }),
      saveDevice: createAuthEndpoint("/devices/:id", { method: "PUT", scope: "http" }, async (ctx) => {
        const userId = await owner(ctx, clientId);
        if (!userId) return unauthorized();
        const device = readDevice(ctx.params?.id ?? "", ctx.body);
        if (!device) return invalidRequest();
        saveDevice(database, userId, device);
        return answer({});
      }),
      deleteDevice: createAuthEndpoint("/devices/:id", { method: "DELETE", scope: "http" }, async (ctx) => {
        const userId = await owner(ctx, clientId);
        if (!userId) return unauthorized();
        const id = ctx.params?.id ?? "";
        if (!ID.test(id)) return invalidRequest();
        deleteDevice(database, userId, id);
        return answer({});
      }),
    },
    onRequest: limitPerAddress(/^\/api\/auth\/devices(\/|$)/),
  } satisfies BetterAuthPlugin;
}
