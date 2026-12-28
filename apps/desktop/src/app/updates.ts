/**
 * In-app updates as the window sees them (ADR 0015). The desktop shell does all of it:
 * looking for a new version, checking a package against the key built into the program,
 * the backup before, the install. The window reads the state and passes on a person's
 * choice together with their session, and the shell asks the school's API whether that
 * person may (`updates.manage`). The browser build has no shell and no updates.
 */
import { getToken } from "@/api/client";

export type UpdateChoice = "now" | "tonight" | "later";

export type UpdateCheck =
  | { result: "up_to_date" }
  | { result: "update"; version: string }
  | { result: "after_server"; version: string; server: string }
  | { result: "no_package"; server: string }
  | { result: "server_unknown" }
  | { result: "failed"; reason: string };

export type UpdateBusy =
  | { step: "checking" | "verifying" | "backing_up" | "installing" }
  | { step: "downloading"; received: number; total: number | null };

export type UpdateResult =
  | "done"
  | "not_installed"
  | "backup_refused"
  | "no_copy"
  | "put_back"
  | "cut_short"
  | "not_put_back";

export interface UpdateOffer {
  version: string;
  how: "in_app" | "file";
  published_at: string | null;
  notes: string;
  page: string | null;
  /** Downloaded and verified already. */
  ready: boolean;
  /** A `.deb` install: the package to download by hand. */
  download: string | null;
  /** Not after "Later", and not while it is planned for the night. */
  announce: boolean;
}

export interface UpdateStatus {
  version: string;
  install: "nsis" | "app_image" | "deb" | null;
  /** Why this PC cannot update itself; `null` when it can. */
  not_here: "system" | "not_installed" | "no_key" | null;
  place: "records" | "client" | null;
  last_check: ({ at: string } & UpdateCheck) | null;
  offer: UpdateOffer | null;
  plan: { version: string; at: string; by: { user_id: string; name: string } } | null;
  missed: { version: string; at: string } | null;
  busy: UpdateBusy | null;
  outcome: {
    result: UpdateResult;
    from: string;
    to: string | null;
    reason: string | null;
    at: string;
    records_as_before: boolean;
    message: string;
  } | null;
  problem: { code: string; message: string; at: string } | null;
}

/** An installer found on a stick or in Downloads. Believed only once the shell has checked it. */
export interface UpdateFile {
  path: string;
  name: string;
  signed: boolean;
}

/** What the shell answers when it does not do what was asked. */
export interface UpdateStop {
  code: string;
  message: string;
}

export function isUpdateStop(value: unknown): value is UpdateStop {
  return (
    typeof value === "object" &&
    value !== null &&
    typeof (value as UpdateStop).code === "string" &&
    typeof (value as UpdateStop).message === "string"
  );
}

function inTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

async function invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(command, args);
}

const token = () => getToken() ?? "";

/** `null` outside the desktop shell. */
export async function updateStatus(): Promise<UpdateStatus | null> {
  if (!inTauri()) return null;
  return invoke<UpdateStatus>("update_status");
}

export function updateCheck(): Promise<UpdateStatus> {
  return invoke<UpdateStatus>("update_check", { token: token() });
}

export function updateChoose(choice: UpdateChoice): Promise<UpdateStatus> {
  return invoke<UpdateStatus>("update_choose", { token: token(), choice });
}

export function updateCancel(): Promise<UpdateStatus> {
  return invoke<UpdateStatus>("update_cancel", { token: token() });
}

export function updateAcknowledge(): Promise<UpdateStatus> {
  return invoke<UpdateStatus>("update_acknowledge", { token: token() });
}

export function updateFromFile(path: string): Promise<UpdateStatus> {
  return invoke<UpdateStatus>("update_from_file", { token: token(), path });
}

export function updateFiles(): Promise<UpdateFile[]> {
  return invoke<UpdateFile[]>("update_files");
}

/** Open the waiting update's page (`page`) or its package (`download`) in the browser. */
export function updateOpen(what: "page" | "download"): Promise<void> {
  return invoke<void>("update_open", { what });
}

/** Megabytes, one decimal: enough for a download's progress. */
export function megabytes(bytes: number): string {
  return (bytes / (1024 * 1024)).toFixed(1);
}
