# Design system rules

How a screen looks: Material Design 3, its tokens declared in `src/ui/tailwind.css`. The
primitives of `src/ui/components/` apply these rules; feature code takes them from there.
They hold for new and changed code; a place that breaks one today is fixed when it is edited.

**DS1** — A colour is an `m3-*` token, or one of the dark-aware `neutral-*` scale. Never a raw Tailwind colour (`text-gray-*`, `bg-white`, `text-red-*`, `border-gray-*`) 🔴.

**DS2** — No `*Legacy` component in new code 🔴.

**DS3** — A shadow is `shadow-elevation-*`, never a raw `shadow-*`.

**DS4** — Surfaces are told apart by their tone (`bg-m3-surface-container-*`), not by a border.

**DS5** — A button is `rounded-xl`, except an `IconButton` of round shape.

**DS6** — A modal is translucent: `bg-m3-surface-container-lowest/85 backdrop-blur-[12px]`, never opaque.

**DS7** — A modal is a header, a content that scrolls, and a footer that holds its actions.

**DS8** — The variant of an action button: `secondary` cancels, `primary` confirms, `danger` destroys.

## Not a finding

- `text-neutral-*`, `bg-neutral-*`, `border-neutral-*`: the dark-aware scale.
- A flat `bg-m3-primary` on a button (never suggest a gradient), its `hover:enabled:bg-m3-primary-container`, and brand colours that stay the same in dark mode.
- `required` left off a `<SelectField>` that always has a default value.
