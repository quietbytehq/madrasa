import { useCallback, useEffect, useRef, useState } from "react";
import { Link, useSearchParams } from "react-router-dom";
import { api } from "@/api/endpoints";
import type { UpdateHub, UpdatePermit } from "@/api/types";
import { useConnection } from "@/app/connection";
import { Button } from "@/components/ui/Button";
import { Card } from "@/components/ui/Card";
import { Dialog } from "@/components/ui/Dialog";
import { Input } from "@/components/ui/Input";
import { Spinner } from "@/components/ui/Spinner";
import { useToast } from "@/components/ui/Toast";
import { useI18n, type TranslationKey } from "@/i18n";
import { errorMessage } from "@/lib/useAsync";
import {
  isUpdateStop,
  megabytes,
  updateAcknowledge,
  updateCancel,
  updateCheck,
  updateChoose,
  updateFiles,
  updateFromFile,
  updateOpen,
  updateStatus,
  type UpdateChoice,
  type UpdateFile,
  type UpdateStatus,
} from "@/app/updates";

/** Sent on the window after anything here changes, so the notice in the frame follows. */
export const UPDATE_CHANGED = "madrasa:update-changed";

/** A problem's own line, for the codes that have one. */
const PROBLEM_TITLES: Record<string, TranslationKey> = {
  refused: "updates.problem.refused",
  backup: "updates.problem.backup",
  download: "updates.problem.download",
  install: "updates.problem.install",
  not_allowed: "updates.problem.not_allowed",
  ahead_of_server: "updates.problem.ahead_of_server",
};

/**
 * Settings → Updates: the version in use, looking for a new one (by hand, and daily unless
 * turned off), what is new, and the choice of installing now, tonight or later; for a school
 * without internet, the same from a file. Everything is done by the desktop shell, which asks
 * the school's records whether this person may; the card only shows and passes on.
 */
export function UpdatesCard() {
  const { t, formatDate } = useI18n();
  const toast = useToast();
  const [params, setParams] = useSearchParams();
  const [status, setStatus] = useState<UpdateStatus | null | undefined>(undefined);
  const [permit, setPermit] = useState<UpdatePermit | null>(null);
  const [hub, setHub] = useState<UpdateHub | null>(null);
  const outbox = useConnection()?.outbox ?? null;
  const [working, setWorking] = useState(false);
  const [reviewing, setReviewing] = useState(false);
  const [files, setFiles] = useState<UpdateFile[] | null>(null);
  const [path, setPath] = useState("");
  const alive = useRef(true);

  const show = useCallback((next: UpdateStatus | null) => {
    if (!alive.current) return;
    setStatus(next);
    window.dispatchEvent(new Event(UPDATE_CHANGED));
  }, []);
  const refresh = useCallback(() => updateStatus().then(show, () => undefined), [show]);

  useEffect(() => {
    alive.current = true;
    updateStatus().then(
      (s) => alive.current && setStatus(s),
      () => alive.current && setStatus(null),
    );
    api.updatePermit().then(
      (p) => alive.current && setPermit(p),
      () => undefined,
    );
    return () => {
      alive.current = false;
    };
  }, []);

  // While the shell works (a download, the backup), follow it closely; otherwise look now
  // and then, for what the daily check or the night's plan did.
  const busy = working || Boolean(status?.busy);
  const absent = status === null;
  useEffect(() => {
    if (absent) return;
    const every = window.setInterval(refresh, busy ? 1000 : 60_000);
    return () => window.clearInterval(every);
  }, [busy, refresh, absent]);

  // The notice in the frame links here with ?update=1: open what is new at once.
  const asked = params.get("update") === "1";
  useEffect(() => {
    if (asked && status?.offer) {
      setReviewing(true);
      setParams(
        (p) => {
          p.delete("update");
          return p;
        },
        { replace: true },
      );
    }
  }, [asked, status?.offer, setParams]);

  // Before the choice is made: does head office's hub run an older version than the one
  // waiting? Only the PC with the records can know, and only it sends records to the hub.
  const waitingVersion = status?.offer?.version;
  const holdsRecords = status?.place === "records";
  useEffect(() => {
    setHub(null);
    if (!reviewing || !waitingVersion || !holdsRecords) return;
    let asked = true;
    api.updateHub(waitingVersion).then(
      (h) => asked && alive.current && setHub(h),
      () => undefined,
    );
    return () => {
      asked = false;
    };
  }, [reviewing, waitingVersion, holdsRecords]);

  if (!status) return null;

  /** Ask the shell for something; what it refuses is shown by the card, not as a toast. */
  const run = async (ask: () => Promise<UpdateStatus>) => {
    setWorking(true);
    try {
      show(await ask());
      return true;
    } catch (err) {
      if (!isUpdateStop(err)) {
        toast.push({ kind: "error", title: errorMessage(err, t("app.error.generic")) });
      }
      await refresh();
      return false;
    } finally {
      if (alive.current) setWorking(false);
    }
  };

  const choose = async (choice: UpdateChoice) => {
    setReviewing(false);
    await run(() => updateChoose(choice));
  };

  const saveDaily = async (daily_check: boolean) => {
    try {
      const saved = await api.saveUpdateSettings({ daily_check });
      setPermit((p) => (p ? { ...p, daily_check: saved.daily_check } : p));
      toast.push({ kind: "success", title: t("common.saved") });
    } catch (err) {
      toast.push({ kind: "error", title: errorMessage(err, t("app.error.generic")) });
    }
  };

  const when = (at: string) => formatDate(at, { dateStyle: "medium", timeStyle: "short" });
  const { offer, plan, missed, outcome, problem, last_check: last } = status;
  const selfUpdating = status.not_here === null;
  const onRecords = status.place === "records";

  return (
    <Card
      id="updates"
      title={t("updates.title")}
      actions={
        <Button
          size="sm"
          variant="secondary"
          loading={status.busy?.step === "checking"}
          disabled={busy}
          onClick={() => run(updateCheck)}
        >
          {t("updates.checkNow")}
        </Button>
      }
    >
      <div className="flex flex-col gap-3">
        <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm">
          <dt className="text-muted">{t("updates.version")}</dt>
          <dd className="text-text" data-testid="update-version">
            {status.version}
          </dd>
          {status.place === "client" && (
            <>
              <dt className="text-muted">{t("updates.server")}</dt>
              <dd className="text-text" data-testid="update-server">
                {outbox?.server_version ?? t("updates.server.unknown")}
              </dd>
            </>
          )}
          <dt className="text-muted">{t("updates.install")}</dt>
          <dd className="text-text" data-testid="update-install">
            {t(`updates.install.${status.install ?? "none"}`)}
          </dd>
          <dt className="text-muted">{t("updates.lastCheck")}</dt>
          <dd className="text-text" data-testid="update-last-check">
            {last ? (
              <>
                {when(last.at)}
                {" · "}
                {t(`updates.check.${last.result}`, {
                  version: "version" in last ? last.version : "",
                  server: "server" in last ? last.server : "",
                  reason: "reason" in last ? last.reason : "",
                })}
              </>
            ) : (
              t("updates.never")
            )}
          </dd>
        </dl>

        {status.place === "client" &&
          outbox?.order === "client_older" &&
          outbox.server_version &&
          !offer && (
            <p
              data-testid="update-behind"
              className="rounded border border-warning bg-warning-bg p-3 text-sm text-text"
            >
              {t("updates.behind.card", { server: outbox.server_version })}
            </p>
          )}

        {status.busy && (
          <p role="status" className="flex items-center gap-2 text-sm text-text">
            <Spinner size="sm" />
            {status.busy.step === "downloading"
              ? status.busy.total
                ? t("updates.busy.downloading", {
                    received: megabytes(status.busy.received),
                    total: megabytes(status.busy.total),
                  })
                : t("updates.busy.downloadingUnknown", {
                    received: megabytes(status.busy.received),
                  })
              : t(`updates.busy.${status.busy.step}`)}
          </p>
        )}

        {outcome && (
          <div
            role={outcome.result === "done" ? "status" : "alert"}
            data-testid="update-outcome"
            className={
              outcome.result === "done"
                ? "rounded border border-border bg-success-bg p-3 text-sm text-text"
                : "rounded border border-border bg-warning-bg p-3 text-sm text-text"
            }
          >
            <p>{t(`updates.outcome.${outcome.result}`, { to: outcome.to ?? "" })}</p>
            {outcome.reason && outcome.result !== "done" && (
              <p className="mt-1 break-words text-xs text-muted" dir="ltr">
                {t("updates.outcome.reason", { reason: outcome.reason })}
              </p>
            )}
            <div className="mt-2">
              <Button
                size="sm"
                variant="secondary"
                disabled={busy}
                onClick={() => run(updateAcknowledge)}
              >
                {t("action.dismiss")}
              </Button>
            </div>
          </div>
        )}

        {problem && (
          <div
            role="alert"
            data-testid="update-problem"
            className="rounded border border-border bg-warning-bg p-3 text-sm text-text"
          >
            <p className="font-medium">
              {t(PROBLEM_TITLES[problem.code] ?? "updates.problem.generic")}
            </p>
            <p className="mt-1 text-xs" dir="ltr">
              {problem.message}
            </p>
            <div className="mt-2">
              <Button
                size="sm"
                variant="secondary"
                disabled={busy}
                onClick={() => run(updateAcknowledge)}
              >
                {t("action.dismiss")}
              </Button>
            </div>
          </div>
        )}

        {missed && !plan && (
          <p
            role="status"
            className="rounded border border-border bg-warning-bg p-3 text-sm text-text"
          >
            {t("updates.missed", { version: missed.version })}
          </p>
        )}

        {offer && (
          <div
            data-testid="update-offer"
            className="flex flex-wrap items-center justify-between gap-2 rounded border border-border bg-selection p-3"
          >
            <div className="text-sm text-text">
              <p className="font-medium">
                {t(offer.how === "file" ? "updates.available.file" : "updates.available", {
                  version: offer.version,
                })}
              </p>
              {plan && (
                <p className="mt-1 text-xs">
                  {t("updates.planned", {
                    version: plan.version,
                    time: formatDate(plan.at, { timeStyle: "short" }),
                  })}{" "}
                  {t("updates.planned.by", { name: plan.by.name })}
                </p>
              )}
            </div>
            <div className="flex items-center gap-2">
              {plan && (
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={busy}
                  onClick={() => run(updateCancel)}
                >
                  {t("updates.planned.cancel")}
                </Button>
              )}
              <Button size="sm" disabled={busy} onClick={() => setReviewing(true)}>
                {t(selfUpdating ? "updates.review" : "updates.reviewOnly")}
              </Button>
            </div>
          </div>
        )}

        {permit && onRecords && selfUpdating && !permit.backup_ready && (
          <p className="text-xs text-text">
            {t("updates.backupNotReady")}{" "}
            <Link to="/backup" className="text-blue underline">
              {t("nav.backup")}
            </Link>
          </p>
        )}

        {status.not_here === "system" && (
          <p className="text-xs text-muted">{t("updates.system.body")}</p>
        )}
        {status.not_here === "not_installed" && (
          <p className="text-xs text-muted">{t("updates.notHere.not_installed")}</p>
        )}
        {status.not_here === "no_key" && (
          <p className="text-xs text-muted">{t("updates.notHere.no_key")}</p>
        )}

        {permit && (
          <label className="flex items-start gap-2 text-sm text-text">
            <input
              type="checkbox"
              className="mt-0.5"
              checked={permit.daily_check}
              onChange={(e) => saveDaily(e.target.checked)}
            />
            <span>
              {t("updates.daily")}
              <span className="block text-xs text-muted">{t("updates.daily.hint")}</span>
            </span>
          </label>
        )}

        {selfUpdating && (
          <div className="border-t border-border pt-3">
            <h3 className="text-sm font-medium text-text">{t("updates.file.title")}</h3>
            <p className="mt-1 text-xs text-muted">{t("updates.file.hint")}</p>
            <div className="mt-2 flex flex-col gap-2">
              <div>
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={busy}
                  onClick={() => updateFiles().then(setFiles, () => setFiles([]))}
                >
                  {t("updates.file.look")}
                </Button>
              </div>
              {files && files.length === 0 && (
                <p className="text-xs text-muted">{t("updates.file.none")}</p>
              )}
              {files && files.length > 0 && (
                <ul className="flex flex-col gap-1" data-testid="update-files">
                  {files.map((file) => (
                    <li key={file.path} className="flex items-center justify-between gap-2 text-sm">
                      <span className="min-w-0">
                        <span className="block text-text" dir="ltr">
                          {file.name}
                        </span>
                        <span className="block break-all text-2xs text-muted" dir="ltr">
                          {file.path}
                        </span>
                        {!file.signed && (
                          <span className="block text-xs text-text">
                            {t("updates.file.unsigned")}
                          </span>
                        )}
                      </span>
                      <Button
                        size="sm"
                        variant="secondary"
                        disabled={busy}
                        onClick={() => run(() => updateFromFile(file.path))}
                      >
                        {t("updates.file.use")}
                      </Button>
                    </li>
                  ))}
                </ul>
              )}
              <form
                className="flex items-end gap-2"
                onSubmit={(e) => {
                  e.preventDefault();
                  if (path.trim()) void run(() => updateFromFile(path));
                }}
              >
                <Input
                  label={t("updates.file.path")}
                  value={path}
                  onChange={(e) => setPath(e.target.value)}
                  className="w-96 max-w-full"
                  dir="ltr"
                />
                <Button type="submit" size="sm" variant="secondary" disabled={busy || !path.trim()}>
                  {t("updates.file.use")}
                </Button>
              </form>
            </div>
          </div>
        )}
      </div>

      {offer && (
        <Dialog
          open={reviewing}
          onClose={() => setReviewing(false)}
          size="lg"
          title={t("updates.dialog.title", { version: offer.version })}
          description={
            offer.published_at ? formatDate(offer.published_at, { dateStyle: "long" }) : undefined
          }
          footer={
            selfUpdating ? (
              <>
                <Button variant="secondary" onClick={() => choose("later")}>
                  {t("updates.choice.later")}
                </Button>
                <Button variant="secondary" onClick={() => choose("tonight")}>
                  {t("updates.choice.tonight")}
                </Button>
                <Button onClick={() => choose("now")}>{t("updates.choice.now")}</Button>
              </>
            ) : (
              <>
                <Button variant="secondary" onClick={() => choose("later")}>
                  {t("updates.choice.later")}
                </Button>
                {offer.download && (
                  <Button
                    onClick={() =>
                      updateOpen("download").catch((err) =>
                        toast.push({
                          kind: "error",
                          title: isUpdateStop(err) ? err.message : t("app.error.generic"),
                        }),
                      )
                    }
                  >
                    {t("updates.system.open")}
                  </Button>
                )}
              </>
            )
          }
        >
          <div className="flex flex-col gap-3 text-sm text-text">
            {hub?.older && (
              <p
                role="alert"
                data-testid="update-hub-older"
                className="rounded border border-warning bg-warning-bg p-3"
              >
                {t("updates.hub.older", {
                  name: hub.name ?? "",
                  hub: hub.version ?? "",
                  version: offer.version,
                })}
              </p>
            )}
            <section>
              <h3 className="font-medium">{t("updates.dialog.notes")}</h3>
              {offer.notes.trim() ? (
                <pre
                  data-testid="update-notes"
                  dir="ltr"
                  className="scrollbar-thin mt-1 max-h-64 overflow-auto whitespace-pre-wrap rounded border border-border bg-bg p-3 font-sans text-xs"
                >
                  {offer.notes}
                </pre>
              ) : (
                <p className="mt-1 text-xs text-muted">
                  {t(offer.how === "file" ? "updates.dialog.fileNotes" : "updates.dialog.noNotes")}
                </p>
              )}
              {offer.page && (
                <p className="mt-1 break-all text-2xs text-muted" dir="ltr">
                  {offer.page}
                </p>
              )}
            </section>
            {selfUpdating ? (
              <>
                <p>
                  {t(onRecords ? "updates.dialog.safety.records" : "updates.dialog.safety.client")}
                </p>
                {onRecords && <p>{t("updates.dialog.safety.server")}</p>}
                <p className="text-xs text-muted">{t("updates.choice.tonight.hint")}</p>
              </>
            ) : (
              <>
                <p>{t("updates.system.body")}</p>
                {offer.download && (
                  <div className="flex items-center gap-2">
                    <code className="min-w-0 break-all text-2xs" dir="ltr">
                      {offer.download}
                    </code>
                    <Button
                      size="sm"
                      variant="secondary"
                      onClick={() =>
                        navigator.clipboard
                          ?.writeText(offer.download ?? "")
                          .then(() =>
                            toast.push({ kind: "success", title: t("updates.system.copied") }),
                          )
                      }
                    >
                      {t("updates.system.copy")}
                    </Button>
                  </div>
                )}
              </>
            )}
          </div>
        </Dialog>
      )}
    </Card>
  );
}
