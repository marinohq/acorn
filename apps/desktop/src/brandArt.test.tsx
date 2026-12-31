import { render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import source from "../src-tauri/icons/source.svg?raw";
import { AboutPanel } from "./components/AboutPanel";
import { AuthLayout } from "./components/AuthLayout";
import { StartPage } from "./components/StartPage";
import css from "./styles/app.css?raw";

const nothing = () => {};
const start = (hosts: never[] | [{ id: string; label: string; hostname: string; tags: [] }]) =>
  render(
    <StartPage hosts={hosts as never} onConnect={nothing} onBrowse={nothing} onAdd={nothing} />,
  );

it("welcomes with the logo and the chipmunk, which screen readers skip", () => {
  const { container } = render(<AuthLayout intro>form</AuthLayout>);
  expect(container.querySelector(".auth-brand .wordmark")).toBeInTheDocument();
  const mascot = container.querySelector("img.mascot");
  expect(mascot?.getAttribute("src")).toContain("mascot-laptop");
  expect(mascot).toHaveAttribute("alt", "");
  // It stands in where the window is too low for the chipmunk, never beside it.
  expect(container.querySelector(".auth-brand img.padlock")).toHaveAttribute("alt", "");
  expect(css).toMatch(/\.auth-brand \.padlock \{\s*display: none/);
});

it("shows the chipmunk with the way to a server on the empty start page only", () => {
  const { container, unmount } = start([]);
  // One picture, not two above each other.
  expect(container.querySelector(".first-way img.mascot")).toBeInTheDocument();
  expect(container.querySelector(".route")).toBeNull();
  unmount();
  const full = start([{ id: "a", label: "a", hostname: "a", tags: [] }]);
  expect(full.container.querySelector("img.mascot")).toBeNull();
});

it("shows the logo and the chipmunk in About", () => {
  const { container } = render(<AboutPanel notify={vi.fn()} />);
  expect(screen.getByRole("img", { name: "Acorn" })).toBeInTheDocument();
  expect(container.querySelector(".about-brand img.mascot")).toBeInTheDocument();
  expect(container.querySelector("img.padlock")).toBeNull();
});

it("the app icon is the padlock of the brand sheet, not the old terminal prompt", () => {
  expect(source).toContain("#dda58a");
  expect(source).not.toMatch(/linearGradient|M25\.5 38\.5/);
});
