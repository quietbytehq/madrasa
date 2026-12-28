import { useState } from "react";
import { Button } from "@/components/ui/Button";
import { Card } from "@/components/ui/Card";
import { Spinner } from "@/components/ui/Spinner";
import { useToast } from "@/components/ui/Toast";
import { useI18n } from "@/i18n";
import { errorMessage, useAsync } from "@/lib/useAsync";
import { hub } from "../api";
import type { HubUpdate } from "../api";
import { useWhen } from "../format";
import { useFail } from "../session";
import { PageTitle } from "./common";

/** Where every release of Madrasa is listed, for a hub that does not look by itself. */
export const RELEASES_PAGE = "https://github.com/quietbytehq/madrasa/releases";

/** One line to type on the server, with a button that copies it. */
function Command({ text, testId }: { text: string; testId?: string }) {
  const { t } = useI18n();
  const toast = useToast();
  return (
    <div className="mt-1 flex items-start gap-2">
      <code
        data-testid={testId}
        dir="ltr"
        className="min-w-0 flex-1 break-all rounded border border-border bg-bg px-2 py-1.5 text-start font-mono text-xs"
      >
        {text}
      </code>
      <Button
        size="sm"
        variant="secondary"
        aria-label={`${t("hub.version.copy")}: ${text}`}
        onClick={() =>
          void navigator.clipboard
            ?.writeText(text)
            .then(() => toast.push({ kind: "success", title: t("hub.version.copied") }))
        }
      >
        {t("hub.version.copy")}
      </Button>
    </div>
  );
}

/**
 * Which version this hub runs and whether a newer one is published (ADR 0015 §7). The hub
 * installs nothing: the page gives the image and the lines to type on its server.
 */
export function VersionPage() {
  const { t } = useI18n();
  const when = useWhen();
  const fail = useFail();
  const known = useAsync(() => hub.update(), []);
  const [looked, setLooked] = useState<HubUpdate | null>(null);
  const [looking, setLooking] = useState(false);
  const update = looked ?? known.data ?? null;
  const newer = update?.newer ?? null;

  async function look() {
    setLooking(true);
    try {
      setLooked(await hub.lookForUpdate());
    } catch (err) {
      fail(err);
    } finally {
      setLooking(false);
    }
  }

  return (
    <>
      <PageTitle title={t("hub.nav.version")} about={t("hub.version.about")} />
      {!update ? (
        <Card>
          {known.loading ? (
            <Spinner />
          ) : (
            <p role="alert" className="text-sm">
              {errorMessage(known.error, t("hub.error.network"))}
            </p>
          )}
        </Card>
      ) : (
        <div className="flex max-w-3xl flex-col gap-4">
          <Card>
            <dl className="grid grid-cols-[auto_1fr] gap-x-6 gap-y-2 text-sm">
              <dt className="text-muted">{t("hub.version.running")}</dt>
              <dd data-testid="hub-version" dir="ltr" className="text-start font-medium">
                {update.version}
              </dd>
              {update.looks && (
                <>
                  <dt className="text-muted">{t("hub.version.looked")}</dt>
                  <dd data-testid="hub-looked">
                    {update.looked_at ? when(update.looked_at) : t("hub.version.never")}
                  </dd>
                </>
              )}
            </dl>
            {update.looks ? (
              <div className="mt-3 flex flex-wrap items-center gap-3">
                <Button onClick={() => void look()} disabled={looking}>
                  {t("hub.version.check")}
                </Button>
                {update.looked_at && !newer && !update.problem && (
                  <p role="status" data-testid="hub-newest" className="text-sm text-success">
                    {t("hub.version.newest")}
                  </p>
                )}
              </div>
            ) : (
              <p data-testid="hub-looks-off" className="mt-3 text-sm rtl:leading-loose">
                {t("hub.version.off")}{" "}
                <a
                  href={RELEASES_PAGE}
                  target="_blank"
                  rel="noreferrer"
                  className="text-blue underline"
                >
                  {t("hub.version.releases")}
                </a>
              </p>
            )}
            {update.problem && (
              <p
                role="alert"
                data-testid="hub-look-problem"
                className="mt-3 rounded border border-warning bg-warning-bg px-3 py-2 text-sm text-text"
              >
                {update.problem}
              </p>
            )}
          </Card>

          {newer && (
            <Card>
              <h2 data-testid="hub-newer" className="text-base font-semibold text-navy">
                {t("hub.version.newer.title", { version: newer.version })}
              </h2>
              {newer.published_at && (
                <p className="mt-0.5 text-xs text-muted">
                  {t("hub.version.newer.published", { date: when(newer.published_at) })}
                </p>
              )}
              <section className="mt-3 text-sm">
                <h3 className="font-medium">{t("hub.version.notes")}</h3>
                {newer.notes.trim() ? (
                  <pre
                    data-testid="hub-notes"
                    dir="ltr"
                    // Reachable from the keyboard so that long notes can be scrolled.
                    tabIndex={0}
                    className="scrollbar-thin mt-1 max-h-64 overflow-auto whitespace-pre-wrap rounded border border-border bg-bg p-3 text-start font-sans text-xs"
                  >
                    {newer.notes}
                  </pre>
                ) : (
                  <p className="mt-1 text-xs text-muted">{t("hub.version.noNotes")}</p>
                )}
                {newer.page && (
                  <a
                    href={newer.page}
                    target="_blank"
                    rel="noreferrer"
                    className="mt-1 inline-block text-xs text-blue underline"
                  >
                    {t("hub.version.page")}
                  </a>
                )}
              </section>
              <section className="mt-4 text-sm rtl:leading-loose">
                <h3 className="font-medium">{t("hub.version.how")}</h3>
                <p className="mt-1 text-xs text-muted">{t("hub.version.how.about")}</p>
                <ol className="mt-2 flex list-decimal flex-col gap-3 ps-5">
                  <li>{t("hub.version.step.backup")}</li>
                  <li>
                    {t("hub.version.step.pull")}
                    <Command text={newer.pull} testId="hub-pull" />
                  </li>
                  <li>
                    {t("hub.version.step.compose")}
                    <Command text={`NEXUS_IMAGE=${newer.image}`} testId="hub-compose-image" />
                    <Command text="docker compose up -d" />
                  </li>
                  <li>{t("hub.version.step.cloud")}</li>
                </ol>
                <p className="mt-3 text-xs text-muted">{t("hub.version.step.after")}</p>
              </section>
            </Card>
          )}
        </div>
      )}
    </>
  );
}
