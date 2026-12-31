/** The ElevenLabs mark, two bars, in the text colour around it. */
export function ElevenLabsLogo({ size = 16, className = "" }: { size?: number; className?: string }) {
  return (
    <svg width={size} height={size} viewBox="0 0 16 16" fill="currentColor" aria-hidden="true" className={`shrink-0 ${className}`}>
      <path d="M4 2h2.6v12H4zM9.4 2H12v12H9.4z" />
    </svg>
  );
}
