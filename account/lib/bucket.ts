import { createHash, createHmac } from "node:crypto";
import { createReadStream, createWriteStream } from "node:fs";
import { copyFile, mkdir, open, rm } from "node:fs/promises";
import http, { type ClientRequest, type IncomingMessage } from "node:http";
import https from "node:https";
import path from "node:path";
import type { Readable } from "node:stream";
import { pipeline } from "node:stream/promises";
import type { Config } from "./config";

/** Where the files of teams lie, by keys the server makes from ids and hashes. */
export type Bucket = {
  put(key: string, body: AsyncIterable<Buffer>, size: number): Promise<void>;
  /** The bytes from `start` to `end`, both included. */
  get(key: string, start: number, end: number, signal: AbortSignal): Promise<Readable>;
  copy(from: string, to: string): Promise<void>;
  /** Removes the object, or does nothing when there is none. */
  remove(key: string): Promise<void>;
};

const IDLE_MS = 60 * 1000;
const NO_BODY = createHash("sha256").update("").digest("hex");

export function createBucket(config: Config["teamFiles"]): Bucket | null {
  if (!config) return null;
  return config.store === "directory" ? directory(config.dir) : r2(config);
}

/** A directory instead of a bucket, for ACCOUNT_MODE=test. */
function directory(dir: string): Bucket {
  const file = (key: string) => path.join(dir, key);
  return {
    async put(key, body) {
      await mkdir(path.dirname(file(key)), { recursive: true });
      await pipeline(body, createWriteStream(file(key)));
    },
    async get(key, start, end, signal) {
      const handle = await open(file(key));
      return createReadStream("", { fd: handle, start, end, signal });
    },
    copy: (from, to) => copyFile(file(from), file(to)),
    remove: (key) => rm(file(key), { force: true }),
  };
}

export type Credentials = { accessKeyId: string; secretAccessKey: string; region: string };

/** The headers of a request to S3 with its AWS Signature Version 4, all of `headers` signed. */
export function signed(method: string, url: URL, headers: Record<string, string>, payload: string, credentials: Credentials, now = new Date()) {
  const time = now.toISOString().replace(/[-:]|\.\d{3}/g, "");
  const day = time.slice(0, 8);
  const all: Record<string, string> = { ...headers, host: url.host, "x-amz-content-sha256": payload, "x-amz-date": time };
  const names = Object.keys(all).sort();
  const request = [method, url.pathname, "", ...names.map((name) => `${name}:${all[name]}`), "", names.join(";"), payload].join("\n");
  const scope = `${day}/${credentials.region}/s3/aws4_request`;
  const text = ["AWS4-HMAC-SHA256", time, scope, createHash("sha256").update(request).digest("hex")].join("\n");
  const hmac = (key: string | Buffer, value: string) => createHmac("sha256", key).update(value).digest();
  const key = [day, credentials.region, "s3", "aws4_request"].reduce<string | Buffer>(hmac, `AWS4${credentials.secretAccessKey}`);
  const signature = hmac(key, text).toString("hex");
  return {
    ...all,
    authorization: `AWS4-HMAC-SHA256 Credential=${credentials.accessKeyId}/${scope},SignedHeaders=${names.join(";")},Signature=${signature}`,
  };
}

/** Cloudflare R2 through its S3 API. */
function r2({ endpoint, bucket, accessKeyId, secretAccessKey }: Extract<Config["teamFiles"], { store: "r2" }>): Bucket {
  const credentials = { accessKeyId, secretAccessKey, region: "auto" };
  const { request: start } = endpoint.startsWith("http://") ? http : https;

  function send(method: string, key: string, options: { headers?: Record<string, string>; body?: AsyncIterable<Buffer>; size?: number; signal?: AbortSignal } = {}) {
    const url = new URL(`${endpoint}/${bucket}/${key}`);
    const headers = signed(method, url, options.headers ?? {}, options.body ? "UNSIGNED-PAYLOAD" : NO_BODY, credentials);
    return new Promise<IncomingMessage>((resolve, reject) => {
      const request = start(url, { method, headers: { ...headers, "content-length": options.size ?? 0 }, signal: options.signal });
      request.setTimeout(IDLE_MS, () => request.destroy(new Error(`The bucket went quiet during ${method}`)));
      request.once("response", resolve);
      request.on("error", reject);
      if (options.body) pipeline(options.body, request).catch(reject);
      else request.end();
    });
  }

  async function text(response: IncomingMessage): Promise<string> {
    let read = "";
    for await (const chunk of response.setEncoding("utf8")) if (read.length < 2000) read += chunk;
    return read;
  }

  async function answered(method: string, response: IncomingMessage): Promise<string> {
    const status = response.statusCode ?? 0;
    const body = await text(response);
    if (status < 200 || status > 299) {
      (response as IncomingMessage & { req: ClientRequest }).req.destroy();
      throw new Error(`The bucket answered ${status} to ${method}: ${/<Code>(\w+)/.exec(body)?.[1] ?? "no reason"}`);
    }
    return body;
  }

  return {
    async put(key, body, size) {
      await answered("PUT", await send("PUT", key, { body, size }));
    },
    async get(key, start, end, signal) {
      const response = await send("GET", key, { headers: { range: `bytes=${start}-${end}` }, signal });
      if (response.statusCode !== 206) throw new Error(`The bucket answered ${response.statusCode} to GET`);
      return response;
    },
    async copy(from, to) {
      const copied = await answered("copy", await send("PUT", to, { headers: { "x-amz-copy-source": `/${bucket}/${from}` } }));
      if (!copied.includes("CopyObjectResult")) throw new Error("The bucket did not finish a copy");
    },
    async remove(key) {
      await answered("DELETE", await send("DELETE", key));
    },
  };
}
