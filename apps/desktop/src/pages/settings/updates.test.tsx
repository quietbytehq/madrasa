import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { renderWithProviders } from "@/test/render";
import { api } from "@/api/endpoints";
import { SessionProvider } from "@/app/session";
import type { OutboxStatus, UserSummary } from "@/api/types";
import { useConnection, type Connection } from "@/app/connection";
import { DEFAULT_SCHOOL } from "@/lib/school";
import { UpdateNotice } from "@/layout/UpdateNotice";
import {
  updateAcknowledge,
  updateCancel,
  updateCheck,
  updateChoose,
  updateFiles,
  updateFromFile,
  updateOpen,
  updateStatus,
  type UpdateStatus,
} from "@/app/updates";
import { UpdatesCard } from "./UpdatesCard";

vi.mock("@/api/endpoints", () => ({
  api: {
    updatePermit: vi.fn(),
    updateHub: vi.fn(),
    saveUpdateSettings: vi.fn(),
  },
}));

vi.mock("@/app/connection", () => ({ useConnection: vi.fn(() => null) }));

/** This PC is a client of a school server, as its own proxy describes the two. */
function clientOf(server: Partial<OutboxStatus>) {
  const outbox = {
    link: "connected",
    since: "2026-12-28T05:00:00Z",
    last_contact: "2026-12-28T05:00:00Z",
    waiting: 0,
    needs_sign_in: false,
    program: "0.6.2-alpha",
    server_version: null,
    order: null,
    items: [],
    failed: [],
    overwritten: [],
    notices: [],
    sent: [],
    ...server,
  } as OutboxStatus;
  vi.mocked(useConnection).mockReturnValue({
    link: "connected",
    kind: "client",
    outbox,
    hub: null,
    refresh: () => undefined,
  } as Connection);
}

vi.mock("@/app/updates", async () => {
  const actual = await vi.importActual<typeof import("@/app/updates")>("@/app/updates");
  return {
    ...actual,
    updateStatus: vi.fn(),
    updateCheck: vi.fn(),
    updateChoose: vi.fn(),
    updateCancel: vi.fn(),
    updateAcknowledge: vi.fn(),
    updateFromFile: vi.fn(),
    updateFiles: vi.fn(),
    updateOpen: vi.fn(),
  };
});

const quiet: UpdateStatus = {
  version: "0.6.2",
  install: "nsis",
  not_here: null,
  place: "records",
  last_check: null,
  offer: null,
  plan: null,
  missed: null,
  busy: null,
  outcome: null,
  problem: null,
};

const offered: UpdateStatus = {
  ...quiet,
  last_check: { at: "2026-12-28T05:00:00Z", result: "update", version: "0.6.3" },
  offer: {
    version: "0.6.3",
    how: "in_app",
    published_at: "2026-12-27T06:00:00Z",
    notes: "What is new\n- Updates from inside the app",
    page: "https://github.com/quietbytehq/madrasa/releases/tag/v0.6.3-alpha",
    ready: false,
    download: null,
    announce: true,
  },
};

const permit = {
  may_install: true,
  who: { user_id: "u1", name: "Ayesha Khan" },
  version: "0.6.2",
  daily_check: true,
  backup_ready: true,
};

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(useConnection).mockReturnValue(null);
  vi.mocked(api.updateHub).mockResolvedValue({ name: null, version: null, older: false });
  vi.mocked(api.updatePermit).mockResolvedValue(permit);
  vi.mocked(updateStatus).mockResolvedValue(quiet);
});

describe("UpdatesCard", () => {
  it("shows the version in use and looks for a new one when asked", async () => {
    vi.mocked(updateCheck).mockResolvedValue({
      ...quiet,
      last_check: { at: "2026-12-28T05:00:00Z", result: "up_to_date" },
    });
    renderWithProviders(<UpdatesCard />);
    expect(await screen.findByTestId("update-version")).toHaveTextContent("0.6.2");
    expect(screen.getByTestId("update-install")).toHaveTextContent("Windows installer");
    expect(screen.getByTestId("update-last-check")).toHaveTextContent("Not yet");
    expect(screen.queryByTestId("update-offer")).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Check now" }));
    await waitFor(() =>
      expect(screen.getByTestId("update-last-check")).toHaveTextContent("Madrasa is up to date."),
    );
    expect(updateCheck).toHaveBeenCalledTimes(1);
  });

  it("is absent outside the desktop shell", async () => {
    vi.mocked(updateStatus).mockResolvedValue(null);
    renderWithProviders(<UpdatesCard />);
    await waitFor(() => expect(updateStatus).toHaveBeenCalled());
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByText("Updates")).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Check now" })).not.toBeInTheDocument();
  });

  it("shows what is new before anything is installed, with the three choices", async () => {
    vi.mocked(updateStatus).mockResolvedValue(offered);
    vi.mocked(updateChoose).mockResolvedValue({
      ...offered,
      busy: { step: "backing_up" },
    });
    renderWithProviders(<UpdatesCard />);
    expect(await screen.findByText("Version 0.6.3 is ready to install")).toBeInTheDocument();
    // Nothing is chosen from the card itself: the notes come first.
    expect(screen.queryByRole("button", { name: "Install now" })).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "What is new and install" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByText("Madrasa 0.6.3")).toBeInTheDocument();
    expect(within(dialog).getByTestId("update-notes")).toHaveTextContent(
      "Updates from inside the app",
    );
    expect(within(dialog).getByText(/makes a backup of the school's records/)).toBeInTheDocument();
    expect(within(dialog).getByText(/nobody can use Madrasa/)).toBeInTheDocument();
    for (const name of ["Install now", "Tonight at 11 pm", "Later"]) {
      expect(within(dialog).getByRole("button", { name })).toBeInTheDocument();
    }
    expect(updateChoose).not.toHaveBeenCalled();
    await userEvent.click(within(dialog).getByRole("button", { name: "Install now" }));
    await waitFor(() => expect(updateChoose).toHaveBeenCalledWith("now"));
    expect(await screen.findByText(/Making a backup and checking it/)).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("plans it for the night, says who chose and that Madrasa must stay open, and takes it back", async () => {
    const planned: UpdateStatus = {
      ...offered,
      offer: { ...offered.offer!, ready: true, announce: false },
      plan: {
        version: "0.6.3",
        at: "2026-12-28T18:00:00Z",
        by: { user_id: "u1", name: "Ayesha Khan" },
      },
    };
    vi.mocked(updateStatus).mockResolvedValue(offered);
    vi.mocked(updateChoose).mockResolvedValue(planned);
    vi.mocked(updateCancel).mockResolvedValue(offered);
    renderWithProviders(<UpdatesCard />);
    await userEvent.click(await screen.findByRole("button", { name: "What is new and install" }));
    await userEvent.click(screen.getByRole("button", { name: "Tonight at 11 pm" }));
    await waitFor(() => expect(updateChoose).toHaveBeenCalledWith("tonight"));
    expect(await screen.findByText(/will be installed tonight/)).toHaveTextContent(
      "Leave Madrasa open on this PC. Chosen by Ayesha Khan.",
    );
    await userEvent.click(screen.getByRole("button", { name: "Do not install tonight" }));
    await waitFor(() => expect(updateCancel).toHaveBeenCalled());
    await waitFor(() =>
      expect(screen.queryByText(/will be installed tonight/)).not.toBeInTheDocument(),
    );
  });

  it("says in the card what the shell refused, in its own words", async () => {
    const refused: UpdateStatus = {
      ...offered,
      problem: {
        code: "backup",
        message: "The backup made before the update did not pass its check.",
        at: "2026-12-28T05:01:00Z",
      },
    };
    vi.mocked(updateStatus).mockResolvedValueOnce(offered).mockResolvedValue(refused);
    vi.mocked(updateChoose).mockRejectedValue({ code: "backup", message: "x" });
    vi.mocked(updateAcknowledge).mockResolvedValue(offered);
    renderWithProviders(<UpdatesCard />);
    await userEvent.click(await screen.findByRole("button", { name: "What is new and install" }));
    await userEvent.click(screen.getByRole("button", { name: "Install now" }));
    const problem = await screen.findByTestId("update-problem");
    expect(problem).toHaveTextContent(
      "The backup before the update did not succeed, so nothing was installed",
    );
    expect(problem).toHaveTextContent("did not pass its check");
    // The update is still there to try again.
    expect(screen.getByTestId("update-offer")).toBeInTheDocument();
    await userEvent.click(within(problem).getByRole("button", { name: "Dismiss" }));
    await waitFor(() => expect(screen.queryByTestId("update-problem")).not.toBeInTheDocument());
  });

  it("tells how the last update ended until it is dismissed", async () => {
    vi.mocked(updateStatus).mockResolvedValue({
      ...quiet,
      outcome: {
        result: "put_back",
        from: "0.6.2",
        to: "0.6.3",
        reason: "while executing migration 35: boom",
        at: "2026-12-28T05:01:00Z",
        records_as_before: true,
        message: "Madrasa was not updated to version 0.6.3 …",
      },
    });
    vi.mocked(updateAcknowledge).mockResolvedValue(quiet);
    renderWithProviders(<UpdatesCard />);
    const outcome = await screen.findByTestId("update-outcome");
    expect(outcome).toHaveAttribute("role", "alert");
    expect(outcome).toHaveTextContent("Madrasa was not updated to version 0.6.3.");
    expect(outcome).toHaveTextContent("were put back as they were. Nothing is lost.");
    expect(outcome).toHaveTextContent("Technical detail: while executing migration 35: boom");
    await userEvent.click(within(outcome).getByRole("button", { name: "Dismiss" }));
    await waitFor(() => expect(updateAcknowledge).toHaveBeenCalled());
    await waitFor(() => expect(screen.queryByTestId("update-outcome")).not.toBeInTheDocument());
  });

  it("finds an update file on a stick and hands its path to the shell to check", async () => {
    vi.mocked(updateFiles).mockResolvedValue([
      {
        path: "E:\\Madrasa_0.6.3_x64-setup.exe",
        name: "Madrasa_0.6.3_x64-setup.exe",
        signed: true,
      },
      {
        path: "E:\\old\\Madrasa_0.6.1_x64-setup.exe",
        name: "Madrasa_0.6.1_x64-setup.exe",
        signed: false,
      },
    ]);
    vi.mocked(updateFromFile).mockResolvedValue({
      ...offered,
      offer: { ...offered.offer!, how: "file", notes: "", ready: true, page: null },
    });
    renderWithProviders(<UpdatesCard />);
    await userEvent.click(await screen.findByRole("button", { name: "Look for update files" }));
    const list = await screen.findByTestId("update-files");
    expect(within(list).getByText(/Its .sig file is not beside it/)).toBeInTheDocument();
    await userEvent.click(within(list).getAllByRole("button", { name: "Check this file" })[0]!);
    await waitFor(() =>
      expect(updateFromFile).toHaveBeenCalledWith("E:\\Madrasa_0.6.3_x64-setup.exe"),
    );
    expect(
      await screen.findByText("Version 0.6.3, from a file, is ready to install"),
    ).toBeInTheDocument();
    // A typed path goes the same way.
    await userEvent.type(
      screen.getByLabelText("Or type the file's full path"),
      "/media/usb/M.AppImage",
    );
    await userEvent.click(screen.getAllByRole("button", { name: "Check this file" }).at(-1)!);
    await waitFor(() => expect(updateFromFile).toHaveBeenLastCalledWith("/media/usb/M.AppImage"));
  });

  it("offers a .deb install the notes and the download, and no install", async () => {
    vi.mocked(updateStatus).mockResolvedValue({
      ...offered,
      install: "deb",
      not_here: "system",
      offer: {
        ...offered.offer!,
        download:
          "https://github.com/quietbytehq/madrasa/releases/download/v0.6.3-alpha/Madrasa_0.6.3_amd64.deb",
      },
    });
    vi.mocked(updateOpen).mockResolvedValue(undefined);
    renderWithProviders(<UpdatesCard />);
    expect(await screen.findByText(/which the system updates, not Madrasa/)).toBeInTheDocument();
    expect(screen.queryByText("Install from a file")).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "What is new" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByTestId("update-notes")).toBeInTheDocument();
    expect(within(dialog).getByText(/Madrasa_0.6.3_amd64.deb/)).toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: "Install now" })).not.toBeInTheDocument();
    expect(
      within(dialog).queryByRole("button", { name: "Tonight at 11 pm" }),
    ).not.toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole("button", { name: "Open the download" }));
    expect(updateOpen).toHaveBeenCalledWith("download");
  });

  it("turns the daily look off and on in the school's settings", async () => {
    vi.mocked(api.saveUpdateSettings).mockResolvedValue({ daily_check: false });
    renderWithProviders(<UpdatesCard />);
    const daily = await screen.findByRole("checkbox", { name: /Look for a new version every day/ });
    expect(daily).toBeChecked();
    await userEvent.click(daily);
    await waitFor(() =>
      expect(api.saveUpdateSettings).toHaveBeenCalledWith({ daily_check: false }),
    );
    await waitFor(() => expect(daily).not.toBeChecked());
  });

  it("warns on the PC with the records when backups are not set up", async () => {
    vi.mocked(api.updatePermit).mockResolvedValue({ ...permit, backup_ready: false });
    renderWithProviders(<UpdatesCard />);
    expect(await screen.findByText(/Backups are not set up on this PC yet/)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Backup" })).toHaveAttribute("href", "/backup");
  });

  it("on a client PC shows the school server's version and says when this PC is behind it", async () => {
    vi.mocked(updateStatus).mockResolvedValue({ ...quiet, place: "client" });
    clientOf({ server_version: "0.6.3", order: "client_older" });
    const first = renderWithProviders(<UpdatesCard />);
    expect(await screen.findByTestId("update-server")).toHaveTextContent("0.6.3");
    expect(screen.getByTestId("update-behind")).toHaveTextContent(
      "This PC is behind the school server. Choose Check now to get version 0.6.3, or install it from a file.",
    );
    first.unmount();

    // Level with its server: the version, and nothing to do.
    clientOf({ server_version: "0.6.2", order: "same" });
    const second = renderWithProviders(<UpdatesCard />);
    expect(await screen.findByTestId("update-server")).toHaveTextContent("0.6.2");
    expect(screen.queryByTestId("update-behind")).not.toBeInTheDocument();
    second.unmount();

    // The server is out of reach: its version is not known, and none is made up.
    clientOf({ link: "offline" });
    renderWithProviders(<UpdatesCard />);
    expect(await screen.findByTestId("update-server")).toHaveTextContent("Not reached yet");
  });

  it("the PC with the records has no school server to show", async () => {
    renderWithProviders(<UpdatesCard />);
    await screen.findByTestId("update-version");
    expect(screen.queryByTestId("update-server")).not.toBeInTheDocument();
  });

  it("says before installing when head office's hub runs an older version", async () => {
    vi.mocked(updateStatus).mockResolvedValue(offered);
    vi.mocked(api.updateHub).mockResolvedValue({
      name: "Gulshan Education Network",
      version: "0.6.2",
      older: true,
    });
    renderWithProviders(<UpdatesCard />);
    await userEvent.click(await screen.findByRole("button", { name: "What is new and install" }));
    const dialog = await screen.findByRole("dialog");
    const warning = await within(dialog).findByTestId("update-hub-older");
    expect(warning).toHaveTextContent(
      "Head office first: Gulshan Education Network runs Madrasa 0.6.2.",
    );
    expect(warning).toHaveTextContent("if you install 0.6.3 now");
    expect(api.updateHub).toHaveBeenCalledWith("0.6.3");
    // It is said, not decided for the school: the choices are still there.
    expect(within(dialog).getByRole("button", { name: "Install now" })).toBeInTheDocument();
  });

  it("says nothing about the hub when it is level, away, or this PC is a client", async () => {
    vi.mocked(updateStatus).mockResolvedValue(offered);
    vi.mocked(api.updateHub).mockResolvedValue({
      name: "Gulshan Education Network",
      version: "0.6.3",
      older: false,
    });
    const first = renderWithProviders(<UpdatesCard />);
    await userEvent.click(await screen.findByRole("button", { name: "What is new and install" }));
    const dialog = await screen.findByRole("dialog");
    await waitFor(() => expect(api.updateHub).toHaveBeenCalled());
    await new Promise((r) => setTimeout(r, 20));
    expect(within(dialog).queryByTestId("update-hub-older")).not.toBeInTheDocument();
    first.unmount();

    // A client PC sends nothing to the hub: its server does, and is asked there.
    vi.mocked(api.updateHub).mockClear();
    vi.mocked(updateStatus).mockResolvedValue({ ...offered, place: "client" });
    clientOf({ server_version: "0.6.3", order: "client_older" });
    renderWithProviders(<UpdatesCard />);
    await userEvent.click(await screen.findByRole("button", { name: "What is new and install" }));
    await screen.findByRole("dialog");
    await new Promise((r) => setTimeout(r, 20));
    expect(api.updateHub).not.toHaveBeenCalled();
  });

  it("reads right to left in Urdu", async () => {
    vi.mocked(updateStatus).mockResolvedValue(offered);
    renderWithProviders(<UpdatesCard />, { locale: "ur" });
    expect(await screen.findByText("ورژن 0.6.3 انسٹال کے لیے تیار ہے")).toBeInTheDocument();
    expect(document.documentElement.dir).toBe("rtl");
    await userEvent.click(screen.getByRole("button", { name: "نیا کیا ہے اور انسٹال" }));
    const dialog = await screen.findByRole("dialog");
    for (const name of ["ابھی انسٹال کریں", "آج رات 11 بجے", "بعد میں"]) {
      expect(within(dialog).getByRole("button", { name })).toBeInTheDocument();
    }
  });
});

const user: UserSummary = {
  id: "u1",
  school_id: "s1",
  username: "admin",
  full_name: "Ayesha Khan",
  email: null,
  is_active: true,
  roles: ["admin"],
};

function notice(permissions: string[]) {
  return renderWithProviders(
    <SessionProvider initial={{ user, permissions, school: DEFAULT_SCHOOL }}>
      <UpdateNotice />
    </SessionProvider>,
  );
}

describe("UpdateNotice", () => {
  it("tells those who may install that a new version is there, and where to see it", async () => {
    vi.mocked(updateStatus).mockResolvedValue(offered);
    notice(["updates.manage"]);
    const line = await screen.findByTestId("update-notice");
    expect(line).toHaveTextContent("Madrasa 0.6.3 is available.");
    expect(within(line).getByRole("link", { name: "See what is new" })).toHaveAttribute(
      "href",
      "/settings?update=1#updates",
    );
  });

  it("tells everyone else that it is there and who can install it, with no way in", async () => {
    vi.mocked(updateStatus).mockResolvedValue(offered);
    notice(["students.read", "settings.manage"]);
    const line = await screen.findByTestId("update-notice");
    expect(line).toHaveTextContent(
      "Madrasa 0.6.3 is available. The principal or an administrator can install it.",
    );
    expect(within(line).queryByRole("link")).not.toBeInTheDocument();
  });

  it("tells everyone how the last update ended, with the way in for those who may", async () => {
    const ended = (result: "put_back" | "done"): UpdateStatus => ({
      ...quiet,
      outcome: {
        result,
        from: "0.6.2",
        to: "0.6.3",
        reason: null,
        at: "2026-12-28T05:01:00Z",
        records_as_before: result !== "done",
        message: "",
      },
    });
    vi.mocked(updateStatus).mockResolvedValue(ended("put_back"));
    const first = notice(["students.read"]);
    const line = await screen.findByTestId("update-notice");
    expect(line).toHaveTextContent(
      "Madrasa was not updated to version 0.6.3. The school's records are as they were. Tell the principal or an administrator.",
    );
    expect(within(line).queryByRole("link")).not.toBeInTheDocument();
    first.unmount();

    vi.mocked(updateStatus).mockClear();
    vi.mocked(updateStatus).mockResolvedValue(ended("done"));
    const second = notice(["students.read"]);
    const done = await screen.findByTestId("update-notice");
    expect(done).toHaveTextContent("Madrasa was updated to version 0.6.3.");
    expect(within(done).queryByRole("link")).not.toBeInTheDocument();
    second.unmount();

    notice(["updates.manage"]);
    const mine = await screen.findByTestId("update-notice");
    expect(mine).toHaveTextContent("Madrasa was updated to version 0.6.3.");
    expect(within(mine).getByRole("link")).toHaveAttribute("href", "/settings#updates");
  });

  it("is quiet after Later and while the update is planned", async () => {
    vi.mocked(updateStatus).mockResolvedValue({
      ...offered,
      offer: { ...offered.offer!, announce: false },
    });
    notice(["updates.manage"]);
    await waitFor(() => expect(updateStatus).toHaveBeenCalled());
    expect(screen.queryByTestId("update-notice")).not.toBeInTheDocument();
  });

  it("puts an update that did not happen before a new one that is waiting", async () => {
    vi.mocked(updateStatus).mockResolvedValue({
      ...offered,
      outcome: {
        result: "put_back",
        from: "0.6.2",
        to: "0.6.3",
        reason: "boom",
        at: "2026-12-28T05:01:00Z",
        records_as_before: true,
        message: "",
      },
    });
    notice(["updates.manage"]);
    const line = await screen.findByTestId("update-notice");
    expect(line).toHaveTextContent("Madrasa was not updated to version 0.6.3.");
    expect(within(line).getByRole("link", { name: "Details" })).toHaveAttribute(
      "href",
      "/settings#updates",
    );
  });

  it("tells a client PC that is behind its school server to update, and whom to ask", async () => {
    // Its own proxy knows, with or without the desktop shell.
    vi.mocked(updateStatus).mockResolvedValue(null);
    clientOf({ server_version: "0.6.3", order: "client_older" });
    const first = notice(["updates.manage"]);
    const line = await screen.findByTestId("update-notice");
    expect(line).toHaveTextContent(
      "The school server runs Madrasa 0.6.3; this PC still runs 0.6.2. Update this PC.",
    );
    expect(within(line).getByRole("link", { name: "Update this PC" })).toHaveAttribute(
      "href",
      "/settings#updates",
    );
    first.unmount();

    // The server's version is already found: one click to its notes and the choices.
    vi.mocked(updateStatus).mockResolvedValue({ ...offered, place: "client" });
    const second = notice(["updates.manage"]);
    await waitFor(() =>
      expect(screen.getByRole("link", { name: "Update this PC" })).toHaveAttribute(
        "href",
        "/settings?update=1#updates",
      ),
    );
    second.unmount();

    const third = notice(["students.read"]);
    const other = await screen.findByTestId("update-notice");
    expect(other).toHaveTextContent(
      "The school server runs Madrasa 0.6.3; this PC still runs 0.6.2. Ask the principal or an administrator to update this PC.",
    );
    expect(within(other).queryByRole("link")).not.toBeInTheDocument();
    third.unmount();

    // Level with the server: nothing to say.
    vi.mocked(updateStatus).mockResolvedValue(null);
    clientOf({ server_version: "0.6.2", order: "same" });
    notice(["updates.manage"]);
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByTestId("update-notice")).not.toBeInTheDocument();
  });
});
