import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ConfirmationDialog } from "./Dialog";

const renderConfirmation = (
  props: Partial<React.ComponentProps<typeof ConfirmationDialog>> = {},
) => {
  const onCancel = vi.fn();
  const onConfirm = vi.fn();
  render(
    <ConfirmationDialog
      id="test-confirm"
      isOpen
      onCancel={onCancel}
      onConfirm={onConfirm}
      title="Delete?"
      message="It goes for good."
      confirmLabel="Delete"
      cancelLabel="Cancel"
      {...props}
    />,
  );
  return { onCancel, onConfirm };
};

describe("ConfirmationDialog", () => {
  it("closes after its confirm action by default", () => {
    const { onCancel, onConfirm } = renderConfirmation();
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(onCancel).toHaveBeenCalledTimes(1);
  });

  it("#831: leaves closing to the caller when closeOnConfirm is false", () => {
    const { onCancel, onConfirm } = renderConfirmation({ closeOnConfirm: false });
    fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    expect(onConfirm).toHaveBeenCalledTimes(1);
    expect(onCancel).not.toHaveBeenCalled();
  });
});
