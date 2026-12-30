import { useState } from "react";
import { UserRound } from "lucide-react";
import { initial } from "../lib/account";
import type { AccountStatus } from "../lib/types";

/** The account in its circle: the picture of a Google account, else the initial, or a person while signed out. `className` sizes both. */
export function Avatar({ status, icon = 14, className }: { status: AccountStatus | null; icon?: number; className: string }) {
  const [broken, setBroken] = useState<string | null>(null);
  const signedIn = status?.state === "signedIn" ? status : null;
  const picture = signedIn?.picture && signedIn.picture !== broken ? signedIn.picture : null;
  return (
    <span aria-hidden className={`flex shrink-0 items-center justify-center overflow-hidden rounded-full font-semibold ${signedIn ? "bg-avatar text-white" : "bg-white/[.1] text-muted"} ${className}`}>
      {picture ? <img src={picture} alt="" data-account-picture draggable={false} onError={() => setBroken(picture)} className="size-full object-cover" /> : signedIn ? initial(signedIn) : <UserRound size={icon} />}
    </span>
  );
}
