/** Why a request is turned down, thrown by what decides and answered as JSON by what serves the request. */
export class Refused extends Error {
  readonly status: number;
  readonly body: Record<string, unknown>;
  readonly retryAfter: number;

  constructor(status: number, code: string, details: Record<string, unknown> = {}, retryAfter = 0) {
    super(code);
    this.name = "Refused";
    this.status = status;
    this.body = { code, ...details };
    this.retryAfter = retryAfter;
  }
}

/** By name and not by class, which Next builds once for the pages and once more for the start of the server. */
export function isRefused(error: unknown): error is Refused {
  return error instanceof Error && error.name === "Refused";
}

export function refusedHeaders({ retryAfter }: Refused): Record<string, string> {
  return retryAfter ? { "Retry-After": String(retryAfter), "X-Retry-After": String(retryAfter) } : {};
}

export function notFound(): Refused {
  return new Refused(404, "NOT_FOUND");
}

export function invalid(): Refused {
  return new Refused(400, "INVALID_REQUEST");
}
