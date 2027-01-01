import { Menu, MenuButton, MenuItem, MenuItems, MenuSeparator } from "@headlessui/react";
import { Ellipsis } from "lucide-react";
import { Fragment } from "react";
import { IconButton } from "../button";

export interface MenuAction {
  /** Ends the id of its entry: `{menu}-{id}`. */
  id: string;
  /** Already translated. */
  label: string;
  onSelect: () => void;
  isDisabled?: boolean;
  /** Read on hover, already translated: why it is not possible. */
  hint?: string;
  /** Set apart from the one above by a line. */
  isApart?: boolean;
}

interface ActionMenuProps {
  id: string;
  /** What the button opens, for a screen reader (already translated). */
  label: string;
  actions: MenuAction[];
}

/** ActionMenu — a "…" button that opens named actions, by a click or by the keyboard (#1290). */
export function ActionMenu({ id, label, actions }: ActionMenuProps) {
  return (
    <Menu>
      <MenuButton
        as={IconButton}
        id={id}
        size="sm"
        shape="round"
        aria-label={label}
        icon={<Ellipsis size={16} />}
        className="data-[open]:bg-m3-on-surface/12"
      />
      <MenuItems
        anchor={{ to: "bottom start", gap: "4px" }}
        className="z-50 min-w-64 rounded-2xl bg-m3-surface-container py-2 shadow-elevation-3 focus:outline-none"
      >
        {actions.map((action) => (
          <Fragment key={action.id}>
            {action.isApart && <MenuSeparator className="my-2 h-px bg-m3-outline/40" />}
            <MenuItem
              as="button"
              id={`${id}-${action.id}`}
              type="button"
              disabled={action.isDisabled}
              title={action.hint}
              onClick={action.onSelect}
              className="flex w-full items-center px-4 py-2 text-left text-sm text-m3-on-surface data-[disabled]:opacity-50 data-[focus]:bg-m3-on-surface/8"
            >
              {action.label}
            </MenuItem>
          </Fragment>
        ))}
      </MenuItems>
    </Menu>
  );
}
