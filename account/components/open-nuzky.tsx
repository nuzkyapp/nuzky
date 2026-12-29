"use client";

import { useSyncExternalStore } from "react";
import { Note, PrimaryLink } from "./ui";

const SECRET = /^#([A-Za-z0-9_-]{43})$/;

function onHashChange(changed: () => void) {
  window.addEventListener("hashchange", changed);
  return () => window.removeEventListener("hashchange", changed);
}

/** Hands the code in the address's fragment, which the browser never sends to the server, to the app. */
export function OpenNuzky() {
  const hash = useSyncExternalStore(
    onHashChange,
    () => window.location.hash,
    () => null,
  );
  if (hash === null) return null;
  const secret = SECRET.exec(hash)?.[1];
  if (!secret) return <Note>This page needs the code from your computer. Scan the code in Nuzky on your computer again.</Note>;
  return (
    <>
      <PrimaryLink href={`nuzky://link?secret=${secret}`}>Open Nuzky</PrimaryLink>
      <Note>Nuzky for the phone has to be installed. If nothing opens, install it first, then scan the code again.</Note>
    </>
  );
}
