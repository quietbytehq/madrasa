import { useEffect, useState } from "react";
import type { ReactNode } from "react";
import { MonitorUp } from "lucide-react";
import { outboxStatus } from "@/api/client";
import { useI18n } from "@/i18n";

/** How often this PC's own proxy is asked how it stands beside the school server. */
const CLIENT_MS = 2000;
/** While it does not answer as a proxy (this PC holds the records, or it is starting). */
const QUIET_MS = 15_000;

interface Ahead {
  client: string;
  server: string;
  waiting: number;
}

/** A version as people say it: the numbers, without a build's label. */
function plain(version: string): string {
  return /^v?(\d+\.\d+\.\d+)/.exec(version.trim())?.[1] ?? version;
}

/**
 * A client PC never runs ahead of its school server (ADR 0015 §4). When it does (an
 * installer run by hand on this PC first, or a server restored to before its update), this
 * PC's own proxy refuses every request, in the backend. This gate is what the person sees
 * instead of a screen full of failures: which PC to update, and that nothing was lost. It
 * stands above everything that talks to the server, and steps aside by itself when the two
 * agree again; the app then starts as from new.
 */
export function OrderGate({ children, pollMs }: { children: ReactNode; pollMs?: number }) {
  const [ahead, setAhead] = useState<Ahead | null>(null);

  useEffect(() => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const look = async () => {
      const status = await outboxStatus().catch(() => null);
      if (stopped) return;
      if (status?.order === "client_newer" && status.server_version) {
        const next = {
          client: plain(status.program ?? ""),
          server: plain(status.server_version),
          waiting: status.waiting,
        };
        setAhead((was) =>
          was &&
          was.client === next.client &&
          was.server === next.server &&
          was.waiting === next.waiting
            ? was
            : next,
        );
      } else if (status?.order) {
        // Heard again, and this PC is level with the server or behind it.
        setAhead(null);
      }
      // No answer, or the server is out of reach and its version not known: what was known
      // stays. Losing the server does not make the two agree.
      timer = setTimeout(() => void look(), pollMs ?? (status ? CLIENT_MS : QUIET_MS));
    };
    void look();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [pollMs]);

  if (ahead) return <AheadOfServer {...ahead} />;
  return <>{children}</>;
}

function AheadOfServer({ client, server, waiting }: Ahead) {
  const { t } = useI18n();
  return (
    <main
      className="flex h-full items-center justify-center bg-bg p-6"
      data-testid="ahead-of-server"
    >
      <div
        role="alert"
        className="flex max-w-xl flex-col gap-3 rounded border border-border bg-card p-6 text-sm text-text shadow-sm"
      >
        <MonitorUp className="h-8 w-8 text-warning" aria-hidden />
        <h1 className="text-lg font-semibold text-navy dark:text-text">
          {t("updates.ahead.title")}
        </h1>
        <p data-testid="ahead-versions">{t("updates.ahead.versions", { client, server })}</p>
        <p>{t("updates.ahead.why")}</p>
        <p className="font-medium">{t("updates.ahead.do", { client })}</p>
        {waiting > 0 && (
          <p data-testid="ahead-waiting">{t("updates.ahead.waiting", { count: waiting })}</p>
        )}
        <p className="text-xs text-muted">{t("updates.ahead.checking")}</p>
      </div>
    </main>
  );
}
