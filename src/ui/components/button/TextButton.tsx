import type { ButtonHTMLAttributes } from "react";

interface TextButtonProps extends ButtonHTMLAttributes<HTMLButtonElement> {
  id: string;
}

/** An action that reads as a link in a line of text. */
export function TextButton({ type = "button", className = "", ...props }: TextButtonProps) {
  return (
    <button
      type={type}
      className={`rounded-xl text-left text-xs font-medium text-m3-primary hover:enabled:underline disabled:opacity-50 ${className}`}
      {...props}
    />
  );
}
