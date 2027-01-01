import { readFileSync } from "node:fs";
import { runInNewContext } from "node:vm";
import { expect, test, vi } from "vitest";

const desktop = readFileSync(new URL("../static/desktop.js", import.meta.url), "utf8");

function loadBridge(href = "https://tauri.localhost/") {
  const invoke = vi.fn().mockResolvedValue({ status: 204, headers: {} });
  const fetch = vi.fn();
  const window = {
    __TAURI__: { core: { invoke } },
    location: { href },
    fetch,
  };
  runInNewContext(desktop, {
    window,
    document: { addEventListener: vi.fn() },
    URL,
    Headers,
    Response,
  });
  return { invoke, fetch, request: window.fetch };
}

test("routes API calls to Tauri and reconstructs empty responses", async () => {
  const { invoke, fetch, request } = loadBridge();
  const reply = await request("/api/settings?local=true", {
    method: "patch",
    headers: { Authorization: "Bearer fixture" },
    body: JSON.stringify({ theme: "light" }),
  });
  expect(invoke).toHaveBeenCalledWith("api_request", {
    method: "PATCH",
    path: "/api/settings?local=true",
    body: { theme: "light" },
    sessionToken: "fixture",
  });
  expect(reply.status).toBe(204);
  expect(reply.body).toBeNull();
  expect(fetch).not.toHaveBeenCalled();
});

test("keeps assets on the browser transport and rejects invalid JSON before IPC", async () => {
  const { invoke, fetch, request } = loadBridge();
  await request("/style.css");
  expect(fetch).toHaveBeenCalledOnce();
  await expect(request("/api/settings", { body: "{" })).rejects.toThrow("valid JSON");
  expect(invoke).not.toHaveBeenCalled();
});
test("matches the desktop protocol and host before routing file requests", async () => {
  const { invoke, fetch, request } = loadBridge("tauri://localhost/record");
  await request("https://other.invalid/api/documents/4/file");
  await request("tauri://other.invalid/api/documents/4/file");
  expect(fetch).toHaveBeenCalledTimes(2);
  expect(invoke).not.toHaveBeenCalled();
  await request(new URL("tauri://localhost/api/documents/4/file"));
  expect(invoke).toHaveBeenCalledWith(
    "api_request",
    expect.objectContaining({ path: "/api/documents/4/file" }),
  );
});
