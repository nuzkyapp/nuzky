import { BlockList, isIP } from "node:net";
import type { DatabaseSync } from "node:sqlite";

/** A computer or phone signed in to the account, and where its other devices find it on the same network; `seenAt` is ISO 8601. */
export type Device = {
  id: string;
  name: string;
  kind: "computer" | "phone";
  key: string;
  addresses: string[];
  port: number;
  seenAt: string;
};

/** Devices kept of an account at most. */
const DEVICE_LIMIT = 20;
/** A device not seen for this long goes. */
const DEVICE_DAYS = 60;

const localIPv4 = new BlockList();
localIPv4.addSubnet("10.0.0.0", 8);
localIPv4.addSubnet("172.16.0.0", 12);
localIPv4.addSubnet("192.168.0.0", 16);
localIPv4.addSubnet("169.254.0.0", 16);
localIPv4.addSubnet("100.64.0.0", 10);
const localIPv6 = new BlockList();
localIPv6.addSubnet("fe80::", 10, "ipv6");
localIPv6.addSubnet("fc00::", 7, "ipv6");

/** An address only the device's own network reaches: private, link-local, carrier-grade NAT or unique local, without a zone. */
export function isLocalAddress(value: unknown): value is string {
  if (typeof value !== "string" || value.includes("%")) return false;
  const version = isIP(value);
  return version === 4 ? localIPv4.check(value) : version === 6 && localIPv6.check(value, "ipv6");
}

export function createDeviceTable(database: DatabaseSync) {
  database.exec(`CREATE TABLE IF NOT EXISTS device (
    user_id TEXT NOT NULL REFERENCES "user"(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    name TEXT NOT NULL,
    kind TEXT NOT NULL,
    key TEXT NOT NULL,
    addresses TEXT NOT NULL,
    port INTEGER NOT NULL,
    seen_at TEXT NOT NULL,
    PRIMARY KEY (user_id, id)
  ) STRICT`);
}

/** Stores the device as seen now and forgets the ones beyond DEVICE_LIMIT that were seen longest ago. */
export function saveDevice(database: DatabaseSync, userId: string, device: Omit<Device, "seenAt">) {
  database
    .prepare("INSERT OR REPLACE INTO device (user_id, id, name, kind, key, addresses, port, seen_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)")
    .run(userId, device.id, device.name, device.kind, device.key, JSON.stringify(device.addresses), device.port, new Date().toISOString());
  database
    .prepare(
      "DELETE FROM device WHERE rowid IN (SELECT rowid FROM device WHERE user_id = ? ORDER BY seen_at DESC, rowid DESC LIMIT -1 OFFSET ?)",
    )
    .run(userId, DEVICE_LIMIT);
}

/** The account's devices, newest seen first. */
export function listDevices(database: DatabaseSync, userId: string): Device[] {
  const rows = database
    .prepare(
      "SELECT id, name, kind, key, addresses, port, seen_at AS seenAt FROM device WHERE user_id = ? ORDER BY seen_at DESC, rowid DESC",
    )
    .all(userId) as (Omit<Device, "addresses"> & { addresses: string })[];
  return rows.map((row) => ({ ...row, addresses: JSON.parse(row.addresses) }));
}

export function deleteDevice(database: DatabaseSync, userId: string, id: string) {
  database.prepare("DELETE FROM device WHERE user_id = ? AND id = ?").run(userId, id);
}

/** Forgets devices not seen for DEVICE_DAYS. */
export function forgetOldDevices(database: DatabaseSync, now = Date.now()) {
  database.prepare("DELETE FROM device WHERE seen_at < ?").run(new Date(now - DEVICE_DAYS * 24 * 60 * 60 * 1000).toISOString());
}
