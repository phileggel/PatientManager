import type { ReactNode } from "react";
import { ReportProblemLink } from "./ReportProblemLink";

interface ErrorNoticeProps {
  id: string;
  /** `page`: in place of a page's content. `box`: a coloured block. `text`: a line of text. */
  variant?: "page" | "box" | "text";
  title?: string;
  /** The buttons shown before the report action. */
  actions?: ReactNode;
  className?: string;
  /** The message. */
  children: ReactNode;
}

const variantClass = {
  page: "rounded-xl bg-m3-error-container p-6 text-m3-on-error-container",
  box: "rounded-xl bg-m3-error-container p-4 text-m3-on-error-container",
  text: "text-m3-error",
};

/**
 * #349 — an error or a refusal shown in a page or a window, with its report action.
 * A message under a field is none: the field shows it, with no action.
 */
export function ErrorNotice({
  id,
  variant = "box",
  title,
  actions,
  className = "",
  children,
}: ErrorNoticeProps) {
  const link = <ReportProblemLink id={`${id}-report`} />;

  if (!title) {
    return (
      <div id={id} role="alert" className={`text-sm ${variantClass[variant]} ${className}`}>
        {children} {link}
      </div>
    );
  }
  return (
    <div id={id} role="alert" className={`${variantClass[variant]} ${className}`}>
      {variant === "page" ? (
        <h2 className="mb-2 text-lg font-semibold">{title}</h2>
      ) : (
        <p className="mb-1 font-medium">{title}</p>
      )}
      <p className="text-sm">{children}</p>
      <div className="mt-3 flex items-center gap-2">
        {actions}
        {link}
      </div>
    </div>
  );
}
