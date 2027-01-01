import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ActionMenu } from "./ActionMenu";

const onEdit = vi.fn();
const onRemove = vi.fn();

describe("ActionMenu (#1290)", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    render(
      <ActionMenu
        id="demo-more"
        label="More actions"
        actions={[
          { id: "edit", label: "Edit", onSelect: onEdit },
          { id: "link", label: "Link", onSelect: vi.fn(), isDisabled: true },
          { id: "remove", label: "Remove", onSelect: onRemove, isApart: true },
        ]}
      />,
    );
  });

  it("names its actions once opened, each with its id", async () => {
    expect(screen.queryByRole("menuitem")).not.toBeInTheDocument();

    await userEvent.click(screen.getByRole("button", { name: "More actions" }));

    expect(screen.getAllByRole("menuitem").map((entry) => entry.id)).toEqual([
      "demo-more-edit",
      "demo-more-link",
      "demo-more-remove",
    ]);
    await userEvent.click(screen.getByRole("menuitem", { name: "Edit" }));
    expect(onEdit).toHaveBeenCalledOnce();
    expect(screen.queryByRole("menuitem")).not.toBeInTheDocument();
  });

  it("is used with the keyboard, an action that is not possible passed over", async () => {
    screen.getByRole("button", { name: "More actions" }).focus();
    await userEvent.keyboard("{Enter}{ArrowDown}{Enter}");
    expect(onRemove).toHaveBeenCalledOnce();
  });

  it("closes with Escape and chooses nothing", async () => {
    await userEvent.click(screen.getByRole("button", { name: "More actions" }));
    await userEvent.keyboard("{Escape}");
    expect(screen.queryByRole("menuitem")).not.toBeInTheDocument();
    expect(onEdit).not.toHaveBeenCalled();
  });
});
