// Talking to the server. Every address is relative, so it works under Home Assistant's
// ingress path and standalone alike.
const base = new URL("./", location.href.split("#")[0]);

export function url(path, query) {
  const u = new URL("api/" + path, base);
  if (query) for (const [k, v] of Object.entries(query)) if (v !== undefined && v !== null) u.searchParams.set(k, v);
  return u.toString();
}

export class ApiError extends Error {
  constructor(status, msg, details) {
    super(msg);
    this.status = status;
    this.details = details;
  }
}

export async function api(path, { method = "GET", body, query, signal } = {}) {
  const opts = { method, headers: { "x-roost": "1" }, signal, credentials: "same-origin" };
  if (body !== undefined) {
    opts.headers["content-type"] = "application/json";
    opts.body = JSON.stringify(body);
  }
  let res;
  try {
    res = await fetch(url(path, query), opts);
  } catch (e) {
    if (e.name === "AbortError") throw e;
    throw new ApiError(0, "Can't reach Roost File Manager. Check the connection.");
  }
  if (res.status === 401) {
    location.href = new URL("auth/login", base).toString();
    throw new ApiError(401, "Please sign in.");
  }
  const text = await res.text();
  let data = null;
  try { data = text ? JSON.parse(text) : null; } catch { data = null; }
  if (!res.ok) throw new ApiError(res.status, data?.error || `Error ${res.status}`, data?.details);
  return data;
}

export const get = (p, query, opts = {}) => api(p, { query, signal: opts.signal });
export const post = (p, body) => api(p, { method: "POST", body });
export const del = (p) => api(p, { method: "DELETE" });

/** Send one piece of an upload. */
export async function putChunk(id, offset, blob, signal) {
  const res = await fetch(url(`upload/${id}`, { offset }), { method: "PUT", headers: { "x-roost": "1", "content-type": "application/octet-stream" }, body: blob, signal });
  const data = await res.json().catch(() => ({}));
  if (!res.ok) throw new ApiError(res.status, data.error || "Upload failed", data.details);
  return data;
}
