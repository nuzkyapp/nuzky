import { create } from "zustand";
import type { HistoryKind } from "./revisions";

/** The History dialog: every revision of Your style and My caption styles the account keeps. */
export const useHistory = create<{ open: boolean; kind: HistoryKind }>(() => ({ open: false, kind: "all" }));

export const openHistory = (kind: HistoryKind = "all") => useHistory.setState({ open: true, kind });
