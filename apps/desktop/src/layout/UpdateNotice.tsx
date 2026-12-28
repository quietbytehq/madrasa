import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { useI18n } from "@/i18n";
import { useSession } from "@/app/session";
import { updateStatus, type UpdateStatus } from "@/app/updates";
import { UPDATE_CHANGED } from "@/pages/settings/UpdatesCard";

/**
 * One line in the frame: a new version is waiting, or how the last update ended. Everyone
 * sees it (ADR 0015 §2); those who may install updates also get the way to Settings →
 * Updates, where the notes, the choices and the details are and where the line about the
 * last update is put away.
 */
export function UpdateNotice() {
  const { t } = useI18n();
  const { can } = useSession();
  const may = can("updates.manage");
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

  if (!status) return null;
  const { outcome, offer, missed, plan } = status;

  let text: string | null = null;
  let link = t("updates.notice.details");
  let to = "/settings#updates";
  let tone = "bg-selection";
  if (outcome && outcome.result !== "done") {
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
