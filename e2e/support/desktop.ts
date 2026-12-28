import type { Browser, BrowserContext, Page } from "@playwright/test";
import { tokenFor } from "./api";
import { ADMIN, URLS } from "./env";

export interface DesktopOptions {
  /** Signed in as this user; `null` for the login screen. */
  user?: string | null;
  /** The API the app talks to: the school server itself, or a client's proxy. */
  api?: string;
  lang?: "en" | "ur";
  theme?: "light" | "dark";
  route?: string;
  viewport?: { width: number; height: number };
  /** What the shell says about updates; by default a PC that is up to date. */
  update?: Partial<ShellUpdate>;
  /** Done to the browser context before the app's page opens (routes a test answers itself). */
  before?: (context: BrowserContext) => Promise<unknown>;
}

/** The shell's `update_status` (apps/desktop/src/app/updates.ts), as far as the tests set it. */
export interface ShellUpdate {
  version: string;
  install: string | null;
  not_here: string | null;
  place: string | null;
  last_check: unknown;
  offer: {
    version: string;
    how: string;
    published_at: string | null;
    notes: string;
    page: string | null;
    ready: boolean;
    download: string | null;
    announce: boolean;
  } | null;
  plan: unknown;
  missed: unknown;
  busy: unknown;
  outcome: unknown;
  problem: unknown;
}

/** An update that is waiting, with notes, for the tests that need one. */
export const OFFERED: Partial<ShellUpdate> = {
  last_check: { at: "2026-12-28T05:00:00Z", result: "update", version: "0.6.3" },
  offer: {
    version: "0.6.3",
    how: "in_app",
    published_at: "2026-12-27T06:00:00Z",
    notes: "What is new\n- Madrasa updates itself from Settings\n- Corrections",
    page: "https://github.com/quietbytehq/madrasa/releases/tag/v0.6.3-alpha",
    ready: false,
    download: null,
    announce: true,
  },
};

/**
 * The desktop app's front end in a browser page, as it runs inside the desktop shell: the
 * shell's commands (which address is the API at, which mode is this PC in) are answered
 * here, everything else is the real front end against the real API.
 */
export async function openDesktop(
  browser: Browser,
  {
    user = ADMIN,
    api = URLS.school,
    lang = "en",
    theme = "light",
    route = "/",
    viewport,
    update = {},
    before,
  }: DesktopOptions = {},
): Promise<{ page: Page; context: BrowserContext }> {
  const context = await browser.newContext({
    viewport: viewport ?? { width: 1366, height: 768 },
    colorScheme: theme,
    locale: lang === "ur" ? "ur-PK" : "en-PK",
    acceptDownloads: true,
  });
  const token = user ? await tokenFor(user) : null;
  const client = api !== URLS.school;
  await context.addInitScript(
    ({ token, lang, theme, api, client, update }) => {
      // Only on the first page of the context: a reload must keep what the app stored.
      if (!sessionStorage.getItem("e2e.seeded")) {
        sessionStorage.setItem("e2e.seeded", "1");
        localStorage.setItem("madrasa.locale", lang);
        localStorage.setItem("madrasa.theme", theme);
        if (token) localStorage.setItem("madrasa.session", token);
      }
      const mode = client
        ? {
            mode: "client",
            server_url: "https://127.0.0.1:47871",
            fingerprint: "AA:BB",
            listen_port: 8471,
          }
        : { mode: "standalone", server_url: null, fingerprint: null, listen_port: 8471 };
      // The shell's side of updates: it remembers a choice as the real one does, also over
      // a reload, and installs nothing.
      const UPDATE = "e2e.update";
      type Kept = Record<string, unknown> & {
        offer: (Record<string, unknown> & { version: string }) | null;
      };
      const kept = (): Kept => {
        const saved = sessionStorage.getItem(UPDATE);
        if (saved) return JSON.parse(saved) as Kept;
        return {
          version: "0.6.2",
          install: "nsis",
          not_here: null,
          place: client ? "client" : "records",
          last_check: null,
          offer: null,
          plan: null,
          missed: null,
          busy: null,
          outcome: null,
          problem: null,
          ...update,
        } as Kept;
      };
      const keep = (next: Kept) => {
        sessionStorage.setItem(UPDATE, JSON.stringify(next));
        return next;
      };
      (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
        metadata: {
          currentWindow: { label: "main" },
          currentWebview: { windowLabel: "main", label: "main" },
        },
        transformCallback: () => 0,
        invoke: async (
          cmd: string,
          args: { config?: unknown; token?: string; choice?: string },
        ) => {
          // As the shell does: nothing about updates is changed without a session.
          if (cmd.startsWith("update_") && "token" in (args ?? {}) && !args.token) {
            throw { code: "signed_out", message: "Sign in again." };
          }
          const now = kept();
          switch (cmd) {
            case "update_status":
              return now;
            case "update_check":
              return keep({
                ...now,
                last_check: now.offer
                  ? { at: new Date().toISOString(), result: "update", version: now.offer.version }
                  : { at: new Date().toISOString(), result: "up_to_date" },
              });
            case "update_choose":
              if (!now.offer) throw { code: "nothing", message: "There is no update waiting." };
              if (args.choice === "later") {
                return keep({ ...now, plan: null, offer: { ...now.offer, announce: false } });
              }
              if (args.choice === "tonight") {
                const at = new Date();
                at.setHours(23, 0, 0, 0);
                return keep({
                  ...now,
                  offer: { ...now.offer, ready: true, announce: false },
                  plan: {
                    version: now.offer.version,
                    at: at.toISOString(),
                    by: { user_id: "00000000-0000-7000-8000-000000000001", name: "Test Admin" },
                  },
                });
              }
              // "Now" in a browser test: the backup starts and the test ends there.
              return keep({ ...now, busy: { step: "backing_up" } });
            case "update_cancel":
              return keep({
                ...now,
                plan: null,
                offer: now.offer ? { ...now.offer, announce: true } : null,
              });
            case "update_acknowledge":
              return keep({ ...now, outcome: null, problem: null, missed: null });
            case "update_files":
              return [];
            case "update_from_file": {
              const problem = {
                code: "refused",
                message: "The update has no signature, so it was not installed.",
                at: new Date().toISOString(),
              };
              keep({ ...now, problem });
              throw { code: problem.code, message: problem.message };
            }
            case "update_open":
              return null;
            case "api_base_url":
              return api;
            case "get_mode":
              return mode;
            case "set_mode":
              return args.config;
            case "network_info":
              return null;
            case "discover_servers":
              return [];
            default:
              throw new Error(`the test shell has no ${cmd}`);
          }
        },
      };
    },
    { token, lang, theme, api, client, update },
  );
  await before?.(context);
  const page = await context.newPage();
  await page.goto(`${URLS.desktop}${route}`);
  return { page, context };
}

/** Type into the login screen and submit. */
export async function signIn(page: Page, username: string, password: string) {
  await page.getByLabel("Username").fill(username);
  await page.getByLabel("Password").fill(password);
  await page.getByRole("button", { name: "Log in" }).click();
}
