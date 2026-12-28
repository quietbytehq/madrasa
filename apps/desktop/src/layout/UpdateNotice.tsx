import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { useI18n } from "@/i18n";
import { useSession } from "@/app/session";
import { useConnection } from "@/app/connection";
import { updateStatus, type UpdateStatus } from "@/app/updates";
import { UPDATE_CHANGED } from "@/pages/settings/UpdatesCard";

/**
 * One line in the frame: a new version is waiting, or how the last update ended. Everyone
 * sees it (ADR 0015 §2); those who may install updates also get the way to Settings →
 * Updates, where the notes, the choices and the details are and where the line about the
 * last update is put away.
 */
/** A version as people say it: the numbers, without a build's label. */
function plain(version: string): string {
  return /^v?(\d+\.\d+\.\d+)/.exec(version.trim())?.[1] ?? version;
}

export function UpdateNotice() {
  const { t } = useI18n();
  const { can } = useSession();
  const may = can("updates.manage");
  const outbox = useConnection()?.outbox ?? null;
  const [status, setStatus] = useState<UpdateStatus | null>(null);

  useEffect(() => {
    let alive = true;
    const look = () =>
      updateStatus().then(
        (s) => alive && setStatus(s),
        () => undefined,
      );
    look();
    // The daily check and the night's plan happen without this window being asked.
    const every = window.setInterval(look, 5 * 60_000);
    window.addEventListener(UPDATE_CHANGED, look);
    return () => {
      alive = false;
      window.clearInterval(every);
      window.removeEventListener(UPDATE_CHANGED, look);
    };
  }, []);

  // A client PC that is behind its school server: its own proxy knows, with or without
  // the desktop shell and with or without the internet.
  const behind =
    outbox?.order === "client_older" && outbox.server_version
      ? { server: plain(outbox.server_version), client: plain(outbox.program ?? "") }
      : null;
  const { outcome, offer, missed, plan } = status ?? {
    outcome: null,
    offer: null,
    missed: null,
    plan: null,
  };

  let text: string | null = null;
  let link = t("updates.notice.details");
  let to = "/settings#updates";
  let tone = "bg-selection";
  if (behind && !(outcome && outcome.result !== "done") && !plan) {
    // The server's version is this PC's update: found already, its notes and the choices
    // are one click away; not found yet, Settings → Updates is where to look for it.
    text = t(may ? "updates.behind.notice" : "updates.behind.noticeOther", behind);
    link = t("updates.behind.open");
    to = offer ? "/settings?update=1#updates" : "/settings#updates";
    tone = "bg-warning-bg";
  } else if (outcome && outcome.result !== "done") {
    text = t(may ? "updates.notice.failed" : "updates.notice.failedOther", {
      to: outcome.to ?? "",
    });
    tone = "bg-warning-bg";
  } else if (outcome) {
    text = t("updates.notice.done", { to: outcome.to ?? "" });
    tone = "bg-success-bg";
  } else if (missed && !plan && may) {
    text = t("updates.missed", { version: missed.version });
    tone = "bg-warning-bg";
  } else if (offer?.announce) {
    text = t(may ? "updates.notice.available" : "updates.notice.availableOther", {
      version: offer.version,
    });
    link = t("updates.notice.open");
    to = "/settings?update=1#updates";
  }
  if (!text) return null;

  return (
    <div
      role="status"
      data-testid="update-notice"
      className={`${tone} flex items-center justify-center gap-3 px-4 py-1 text-xs text-text rtl:py-2`}
    >
      <span>{text}</span>
      {may && (
        <Link to={to} className="font-semibold text-blue underline">
          {link}
        </Link>
      )}
    </div>
  );
}
