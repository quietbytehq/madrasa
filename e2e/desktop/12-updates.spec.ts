import { expect, test } from "@playwright/test";
import { call, tokenFor, userWithRole } from "../support/api";
import { clippedText, lowContrast } from "../support/checks";
import { OFFERED, openDesktop } from "../support/desktop";
import { PASSWORD, URLS } from "../support/env";

// In-app updates (ADR 0015), the window's side. The shell is the test's own (it installs
// nothing); the school's API is the real one, so who may see and change what is real.
test.describe("Updates", () => {
  test("a new version is announced in the frame, shown with its notes, and chosen for later", async ({
    browser,
  }) => {
    const { page, context } = await openDesktop(browser, { route: "/", update: OFFERED });
    const notice = page.getByTestId("update-notice");
    await expect(notice).toContainText("Madrasa 0.6.3 is available.");
    await notice.getByRole("link", { name: "See what is new" }).click();

    // Straight to what is new: the notes before any choice.
    const dialog = page.getByRole("dialog");
    await expect(dialog).toContainText("Madrasa 0.6.3");
    await expect(dialog.getByTestId("update-notes")).toContainText(
      "Madrasa updates itself from Settings",
    );
    await expect(dialog).toContainText("makes a backup of the school's records and checks it");
    for (const name of ["Install now", "Tonight at 11 pm", "Later"]) {
      await expect(dialog.getByRole("button", { name, exact: true })).toBeVisible();
    }
    await dialog.getByRole("button", { name: "Later", exact: true }).click();
    await expect(dialog).toHaveCount(0);
    // Quiet in the frame, still there in Settings.
    await expect(notice).toHaveCount(0);
    await expect(page.getByTestId("update-offer")).toContainText(
      "Version 0.6.3 is ready to install",
    );
    await expect(page.getByTestId("update-version")).toHaveText("0.6.2");
    await page.reload();
    await expect(page.getByTestId("update-offer")).toBeVisible();
    await expect(page.getByTestId("update-notice")).toHaveCount(0);
    await context.close();
  });

  test("tonight says the hour, who chose and that Madrasa stays open; it can be taken back", async ({
    browser,
  }) => {
    const { page, context } = await openDesktop(browser, {
      route: "/settings?update=1",
      update: OFFERED,
    });
    await page.getByRole("dialog").getByRole("button", { name: "Tonight at 11 pm" }).click();
    const offer = page.getByTestId("update-offer");
    await expect(offer).toContainText("will be installed tonight at");
    await expect(offer).toContainText("Leave Madrasa open on this PC.");
    await expect(page.getByTestId("update-notice")).toHaveCount(0);
    await offer.getByRole("button", { name: "Do not install tonight" }).click();
    await expect(offer).not.toContainText("will be installed tonight");
    await expect(page.getByTestId("update-notice")).toBeVisible();
    await context.close();
  });

  test("the daily look is the school's setting: turned off here, it stays off", async ({
    browser,
  }) => {
    const token = await tokenFor("admin");
    await call("/updates/settings", { method: "PUT", token, body: { daily_check: true } });
    const { page, context } = await openDesktop(browser, { route: "/settings" });
    const daily = page.getByRole("checkbox", { name: /Look for a new version every day/ });
    await expect(daily).toBeChecked();
    await daily.click();
    await expect(daily).not.toBeChecked();
    // Anyone (the shell's timer, nobody signed in) is told so, and nothing more.
    await expect
      .poll(async () => (await call<{ daily_check: boolean }>("/updates/policy")).daily_check)
      .toBe(false);
    await page.reload();
    await expect(
      page.getByRole("checkbox", { name: /Look for a new version every day/ }),
    ).not.toBeChecked();
    await call("/updates/settings", { method: "PUT", token, body: { daily_check: true } });
    await context.close();
  });

  test("a teacher is told a new version is there, and can do nothing about it", async ({
    browser,
  }) => {
    const teacher = await userWithRole("teacher");
    // The demo school's logins have generated passwords; give this one the tests' own.
    await call(`/users/${teacher.id}/password`, {
      method: "POST",
      token: await tokenFor("admin"),
      body: { password: PASSWORD },
    });
    const { page, context } = await openDesktop(browser, {
      user: teacher.username,
      route: "/",
      update: OFFERED,
    });
    const notice = page.getByTestId("update-notice");
    await expect(notice).toHaveText(
      "Madrasa 0.6.3 is available. The principal or an administrator can install it.",
    );
    await expect(notice.getByRole("link")).toHaveCount(0);
    await page.goto(`${URLS.desktop}/settings?update=1`);
    await expect(page.getByTestId("update-offer")).toHaveCount(0);
    await expect(page.getByRole("dialog")).toHaveCount(0);
    // And the API says the same, whatever a window shows.
    const token = await tokenFor(teacher.username);
    await expect(call("/updates/permit", { token })).rejects.toThrow(/403/);
    await expect(
      call("/updates/prepare", { method: "POST", token, body: { to: "0.6.3", how: "in_app" } }),
    ).rejects.toThrow(/403/);
    await expect(
      call("/updates/settings", { method: "PUT", token, body: { daily_check: false } }),
    ).rejects.toThrow(/403/);
    await context.close();
  });

  for (const lang of ["en", "ur"] as const) {
    for (const theme of ["light", "dark"] as const) {
      test(`the card and what is new fit and can be read (${lang}, ${theme})`, async ({
        browser,
      }) => {
        const { page, context } = await openDesktop(browser, {
          route: "/settings?update=1",
          update: OFFERED,
          lang,
          theme,
          viewport: { width: 1366, height: 768 },
        });
        const dialog = page.getByRole("dialog");
        await expect(dialog.getByTestId("update-notes")).toBeVisible();
        if (lang === "ur") {
          await expect(page.locator("html")).toHaveAttribute("dir", "rtl");
          await expect(dialog.getByRole("button", { name: "ابھی انسٹال کریں" })).toBeVisible();
        }
        expect(await clippedText(page)).toEqual([]);
        expect(await lowContrast(page)).toEqual([]);
        await page.keyboard.press("Escape");
        await expect(dialog).toHaveCount(0);
        await page.getByTestId("update-offer").scrollIntoViewIfNeeded();
        expect(await clippedText(page)).toEqual([]);
        expect(await lowContrast(page)).toEqual([]);
        await context.close();
      });
    }
  }

  // ---- the order between a school server and its client PCs (ADR 0015 §4) ----------------
  // What this PC's own proxy says about the two versions is the test's; the screens are real.

  /** This PC's proxy, saying how it stands beside the school server. */
  const proxySays = (order: "same" | "client_older" | "client_newer", server: string) => ({
    link: "connected",
    since: "2026-12-28T05:00:00Z",
    last_contact: "2026-12-28T05:00:00Z",
    waiting: order === "client_newer" ? 2 : 0,
    needs_sign_in: false,
    program: "0.6.2-alpha",
    server_version: server,
    order,
    items: [],
    failed: [],
    overwritten: [],
    notices: [],
    sent: [],
  });

  for (const lang of ["en", "ur"] as const) {
    for (const theme of ["light", "dark"] as const) {
      test(`a PC ahead of its school server is told which PC to update (${lang}, ${theme})`, async ({
        browser,
      }) => {
        let says = proxySays("client_newer", "0.6.1");
        const { page, context } = await openDesktop(browser, {
          route: "/",
          lang,
          theme,
          viewport: { width: 1366, height: 768 },
          before: (context) =>
            context.route("**/__madrasa/outbox/status", (route) => route.fulfill({ json: says })),
        });
        const stopped = page.getByTestId("ahead-of-server");
        await expect(stopped).toBeVisible();
        // Nothing of the app is offered behind it: no menu, no sign-in form.
        await expect(page.getByRole("navigation")).toHaveCount(0);
        await expect(page.getByRole("textbox")).toHaveCount(0);
        if (lang === "en") {
          await expect(page.getByTestId("ahead-versions")).toHaveText(
            "This PC runs Madrasa 0.6.2. The school server runs Madrasa 0.6.1.",
          );
          await expect(stopped).toContainText(
            "on the school server, open Madrasa, go to Settings → Updates and install version 0.6.2",
          );
          await expect(page.getByTestId("ahead-waiting")).toContainText(
            "still waiting to be sent: 2. They are kept",
          );
        } else {
          await expect(page.locator("html")).toHaveAttribute("dir", "rtl");
          await expect(stopped).toContainText("یہ کمپیوٹر اسکول سرور سے نیا ہے");
        }
        expect(await clippedText(page)).toEqual([]);
        expect(await lowContrast(page)).toEqual([]);

        // The school server is updated: the app comes back by itself.
        says = proxySays("same", "0.6.2");
        await expect(stopped).toHaveCount(0, { timeout: 15_000 });
        await expect(page.getByRole("navigation").first()).toBeVisible();
        await context.close();
      });
    }
  }

  test("a PC behind its school server is told in the frame, and Settings says which version", async ({
    browser,
  }) => {
    const { page, context } = await openDesktop(browser, {
      route: "/",
      update: { place: "client" },
      before: (context) =>
        context.route("**/__madrasa/outbox/status", (route) =>
          route.fulfill({ json: proxySays("client_older", "0.6.3") }),
        ),
    });
    const notice = page.getByTestId("update-notice");
    await expect(notice).toContainText(
      "The school server runs Madrasa 0.6.3; this PC still runs 0.6.2. Update this PC.",
    );
    // It keeps working: the app is there under the notice.
    await expect(page.getByRole("navigation").first()).toBeVisible();
    await notice.getByRole("link", { name: "Update this PC" }).click();
    await expect(page.getByTestId("update-server")).toHaveText("0.6.3");
    await expect(page.getByTestId("update-behind")).toContainText(
      "Choose Check now to get version 0.6.3, or install it from a file.",
    );
    expect(await clippedText(page)).toEqual([]);
    expect(await lowContrast(page)).toEqual([]);
    await context.close();
  });
});
