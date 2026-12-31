/** A team's mark: the first letter of its name on a rounded square. `className` sizes it, 18 px unless told otherwise. */
export function TeamMark({ name, className = "size-[18px] rounded-[5px] text-[11px]" }: { name: string; className?: string }) {
  return (
    <span aria-hidden className={`flex shrink-0 items-center justify-center bg-avatar leading-none font-semibold text-white ${className}`}>
      {[...name.trim()][0]?.toLocaleUpperCase() ?? "?"}
    </span>
  );
}
