import { act, fireEvent, render, screen } from "@testing-library/react";
import type { ComponentType } from "react";
import { afterEach, expect, it, vi } from "vitest";
import { Fallback } from "./Fallback";
import { later } from "./later";

const Page = ({ name }: { name: string }) => <p>Page {name}</p>;
afterEach(() => vi.restoreAllMocks());

it("shows a page as soon as its code is there", async () => {
  let arrive: (c: ComponentType<{ name: string }>) => void = () => {};
  const Later = later(() => new Promise<ComponentType<{ name: string }>>((r) => (arrive = r)));
  render(<Later name="one" waiting={<p>Waiting</p>} />);
  expect(screen.getByText("Waiting")).toBeInTheDocument();
  // No timers: React's Suspense would keep the spinner for 300 ms.
  await act(async () => arrive(Page));
  expect(screen.getByText("Page one")).toBeInTheDocument();
});

it("shows it at once when the code was fetched before, and fetches it once", async () => {
  const load = vi.fn(async () => Page);
  const Later = later(load);
  await Later.load();
  render(<Later name="two" waiting={<p>Waiting</p>} />);
  expect(screen.getByText("Page two")).toBeInTheDocument();
  expect(load).toHaveBeenCalledTimes(1);
});

it("tells the page around it when the code can't be fetched, and tries again", async () => {
  vi.spyOn(console, "error").mockImplementation(() => {});
  const load = vi.fn(async () => Page).mockRejectedValueOnce(new Error("gone"));
  const Later = later(load);
  render(
    <Fallback what="This page">
      <Later name="three" />
    </Fallback>,
  );
  expect(await screen.findByText("gone")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Try again" }));
  expect(await screen.findByText("Page three")).toBeInTheDocument();
});
