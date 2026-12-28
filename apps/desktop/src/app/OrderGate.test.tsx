import { act, screen, waitFor } from "@testing-library/react";
import { renderWithProviders } from "@/test/render";
import { outboxStatus } from "@/api/client";
import type { OutboxStatus } from "@/api/types";
import { OrderGate } from "./OrderGate";

vi.mock("@/api/client", async () => {
  const actual = await vi.importActual<typeof import("@/api/client")>("@/api/client");
  return { ...actual, outboxStatus: vi.fn() };
});

function proxy(over: Partial<OutboxStatus>): OutboxStatus {
  return {
    link: "connected",
    since: "2026-12-28T05:00:00Z",
    last_contact: "2026-12-28T05:00:00Z",
    waiting: 0,
    needs_sign_in: false,
    program: "0.7.0-alpha",
    server_version: "0.7.0",
    order: "same",
    items: [],
    failed: [],
    overwritten: [],
    notices: [],
    sent: [],
    ...over,
  };
}

const app = () =>
  renderWithProviders(
    <OrderGate pollMs={10}>
      <p>The app</p>
    </OrderGate>,
  );

beforeEach(() => vi.clearAllMocks());

describe("OrderGate", () => {
  it("lets the app through on the PC with the records, and on a client level with or behind its server", async () => {
    for (const status of [
      null,
      proxy({}),
      proxy({ server_version: "0.8.0", order: "client_older" }),
    ]) {
      vi.mocked(outboxStatus).mockResolvedValue(status);
      const shown = app();
      await waitFor(() => expect(outboxStatus).toHaveBeenCalled());
      await act(() => new Promise((r) => setTimeout(r, 30)));
      expect(screen.getByText("The app")).toBeInTheDocument();
      expect(screen.queryByTestId("ahead-of-server")).not.toBeInTheDocument();
      shown.unmount();
      vi.mocked(outboxStatus).mockClear();
    }
  });

  it("a PC ahead of its school server shows which PC to update instead of the app", async () => {
    vi.mocked(outboxStatus).mockResolvedValue(
      proxy({ server_version: "0.6.2", order: "client_newer", waiting: 3 }),
    );
    app();
    const screenShown = await screen.findByTestId("ahead-of-server");
    expect(screenShown).toHaveTextContent("This PC is newer than the school server");
    expect(screen.getByTestId("ahead-versions")).toHaveTextContent(
      "This PC runs Madrasa 0.7.0. The school server runs Madrasa 0.6.2.",
    );
    expect(screenShown).toHaveTextContent(
      "on the school server, open Madrasa, go to Settings → Updates and install version 0.7.0",
    );
    expect(screen.getByTestId("ahead-waiting")).toHaveTextContent(
      "still waiting to be sent: 3. They are kept",
    );
    expect(screen.queryByText("The app")).not.toBeInTheDocument();

    // The server goes out of reach: that does not make the two agree.
    vi.mocked(outboxStatus).mockResolvedValue(
      proxy({ link: "offline", server_version: null, order: null, waiting: 3 }),
    );
    await act(() => new Promise((r) => setTimeout(r, 60)));
    expect(screen.getByTestId("ahead-of-server")).toBeInTheDocument();

    // The server is updated: the app comes back by itself.
    vi.mocked(outboxStatus).mockResolvedValue(proxy({}));
    expect(await screen.findByText("The app")).toBeInTheDocument();
    expect(screen.queryByTestId("ahead-of-server")).not.toBeInTheDocument();
  });

  it("says nothing about waiting changes when there are none", async () => {
    vi.mocked(outboxStatus).mockResolvedValue(
      proxy({ server_version: "0.6.2", order: "client_newer" }),
    );
    app();
    await screen.findByTestId("ahead-of-server");
    expect(screen.queryByTestId("ahead-waiting")).not.toBeInTheDocument();
  });
});
